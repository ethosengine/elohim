//! P1 projection reconciliation stream — REA commitments converge from the
//! OWN conductor, with peers used as discovery only.
//!
//! ## Why this exists (the incident it cures)
//!
//! Edge-triggered `ReaProjectionSignal`s are the ONLY thing that lands REA
//! commitments into a peer's local SQL projection. If a peer misses the signal
//! (stale binary at signal time, restart window, gossip race), its projection
//! stays divergent — and a reseed on the originating peer collapses to a 409,
//! so the signal never re-fires. adam's storage stayed divergent for 10 days
//! this way (`.claude/deliver/journal-resilient-dual-doorway.md`, root cause
//! #2). Edge-triggered projection with no reconciliation is a P1 gap.
//!
//! ## The controller, on the shared rails
//!
//! This is a NEW STREAM on `reconcile_rails::GapTracker` — the ONE controller
//! pattern. A parallel bespoke fetcher would be a coherence violation. The
//! tracker is reconstructed per sweep (Category C operational state; the durable
//! truth is the DHT, the projection is the index).
//!
//! ## The design contract (binding, from the p2p-design-gate output)
//!
//! - **Peer SQL is discovery ONLY.** We ask connected peers for their
//!   `(id, dht_anchor_hash)` inventory of REA commitments (the extended
//!   `ViewKind::ProjectionInventory` over `/elohim/view-federation/1.0.0`). For
//!   each id missing locally OR present with a DIFFERENT anchor, we call our OWN
//!   conductor's `content_store::get_rea_commitment(id)`. Row content comes
//!   EXCLUSIVELY from the conductor's DHT notary view. Peer bytes are NEVER
//!   written into the projection.
//! - **Upsert through the shared mapping.** Both the post-commit signal handler
//!   and this reconciler funnel the wire Commitment through
//!   `rea_projection::project_commitment_from_wire` → `upsert_with_anchor`.
//! - **Gap discipline.** Conductor-can't-see-it (`get` returns `None`) →
//!   `mark_failed`, retried on the NEXT sweep (never an immediate re-queue — the
//!   freeze-at-partial battle-scar). Counts are observable on `/p2p/status`.
//! - **v1 scope: `rea_commitments` only.** The table discriminator on
//!   `ProjectionInventory` is the seam for agreements / economic_events; this
//!   sweep asks only for `rea_commitments`.
//!
//! ## The content arm (notary-authority Leg 4)
//!
//! Alongside the REA arm, the `content` arm ([`discover_content`] +
//! [`heal_content`]) runs the SAME pattern for the `content` projection — the
//! cross-peer content-anchor reconcile arm that flips scenario 2: a peer (e.g.
//! `elohim.host`) reaches `trust="notarized"` for content whose DHT anchor exists
//! on an authoring conductor but whose `ContentCommitted` signal it never saw
//! (`post_commit` fires only on the authoring conductor). It shares the cadence
//! (both arms run from [`run_discovery`]/[`run_heal`] on the same
//! `PROJECTION_RECONCILE_SECS` tick) and the shared `GapTracker` rails, but
//! keeps its OWN tracker — the id space is disjoint from REA. Its heal
//! entrypoint is the conductor-VERIFIED [`content_diesel::stamp_declared_head`];
//! the anchor value comes EXCLUSIVELY from the node's own
//! `content_store::resolve_content_head`, never from the peer-advertised pair.
//! Its `divergent_anchor` folds into the shared `/p2p/status` counter (the one
//! cross-arm health signal); its heal/miss detail is log-observable, because
//! extending the ts-rs-exported [`ProjectionReconcileStatus`] with content
//! fields would change the `p2p-status` wire shape (owned elsewhere).
//!
//! ## The collectives arm (cross-peer collective identity)
//!
//! Same shape again for the `collectives` projection ([`discover_collectives`] +
//! [`heal_collectives`]). `CollectiveCommitted` post-commit signals fire ONLY on
//! the AUTHORING conductor, so a non-authoring peer never acquires the row at
//! all — `household_resilience` then renders a collective its neighbours can see
//! and it cannot. Peers advertise `(routing-alias id, collective_cid)`; the cid
//! is resolved against the OWN conductor's imagodei cell
//! ([`crate::services::conductor_writes::get_collective_by_cid`] →
//! `imagodei::get_collective_by_action`), which on a full-arc fleet holds every
//! authoring agent's `Collective` entry. Both the signal arm and this arm funnel
//! through ONE mapping, [`crate::db::collectives::project_collective`], so the
//! charter→governance derivation and the slug-alias merge cannot drift apart.
//!
//! Three decisions are load-bearing and deliberately recorded here:
//!
//! - **NULL-`collective_cid` rows are excluded from the inventory** — both from
//!   the local snapshot this arm diffs and from
//!   [`crate::db::collectives::list_collective_cid_inventory`] on the responder
//!   side. A pre-coherence seed row has no DHT identity to reconcile ON;
//!   replicating it would mean adopting a peer's local routing alias as truth,
//!   which is worse than a gap. Such rows stay upgradable IN PLACE — the
//!   `slugAlias` merge in `project_collective` (and this arm's
//!   [`CollectiveGap::CidGap`] fill) stamps the real cid the moment it arrives.
//! - **Own [`GapTracker`], own [`HealPacing`] budget, ordered LAST** (after REA
//!   and content) so it can never starve the two arms that came before it.
//! - **The identity is `collective_cid`; the diesel `id` is a routing alias.**
//!   The tracker is keyed by cid. A local row under the advertised alias that
//!   carries a DIFFERENT cid is [`CollectiveGap::Divergent`]: counted and WARN-
//!   logged, never enqueued — `collectives` carries no declaration-ordering
//!   column, so a heal can never prove a forward move and an enqueue would be a
//!   guaranteed no-op conductor round-trip every sweep. Heal fills, never moves.
//!
//! `h_app_id` partition: this arm reads AND writes `lamad`
//! (`AppContext::default_lamad()`) — the same scope
//! `ReconcileController::on_collective_projected` projects signals into.
//!
//! ## The participations arm (cross-peer membership)
//!
//! The fourth arm ([`discover_participations`] + [`heal_participations`]) closes
//! the same hole one level down, for `collective_participations`. A household's
//! members each affirm membership on their OWN conductor, and
//! `MembershipCommitted` `post_commit` fires only there — so a participation row
//! authored by jessica's node was, before this arm, invisible on matthew's
//! forever. That is what the household-formation E2E measured on 2026-08-20:
//! `GET /db/collectives/family-dowell/participants` answered
//! `{"items": [], "count": 0}` on the peer it reads, while the memberships
//! plainly existed on the peers that authored them.
//!
//! Three decisions, mirroring the collectives arm:
//!
//! - **The identity is the `dht_anchor_hash`** — the Membership entry's
//!   ActionHash, which is ALREADY the local projector's idempotency key. The
//!   diesel row id is a peer-local UUID (two peers projecting one Membership
//!   mint different ones), so it never reaches the wire; the responder puts the
//!   anchor in both inventory slots
//!   ([`crate::db::collectives::list_participation_anchor_inventory`]).
//! - **No divergence class.** A row EITHER carries an anchor or it does not.
//!   There is no "same row, different anchor" case to adjudicate the way the
//!   collectives arm's routing alias creates one, so this arm's gap set is pure
//!   absence — every admitted gap is healable.
//! - **Own [`GapTracker`], own [`HealPacing`] budget, ordered LAST** (after the
//!   collectives arm), for the same reason: the corpus is tiny and the arms
//!   ahead of it carry the fleet's real backlog.
//!
//! Row content comes EXCLUSIVELY from the own conductor's `Membership` entry
//! ([`crate::services::conductor_writes::get_membership_by_anchor`] →
//! `imagodei::get_membership_by_action`), projected through the ONE mapping
//! [`crate::db::memberships::project_membership`] that the post-commit signal
//! arm also uses — so the identity resolution and the household backfill cannot
//! drift between the two arms.
//!
//! `h_app_id` partition: participations are written and read under the canonical
//! [`crate::db::PARTICIPATIONS_HAPP_ID`] (`qahal`), owned by the db-layer
//! functions themselves (they take no `AppContext`), so this arm cannot scope
//! them wrongly even by accident.

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::RwLock;
use ts_rs::TS;

use crate::db::DbPool;
use crate::hc_client::HcClient;
use crate::p2p::head_record_client::PeerHeadRecordFetcher;
use crate::p2p::reconcile_peers::ReconcilePeers;
use crate::p2p::reconcile_rails::GapTracker;
use crate::p2p::view_federation::{
    PROJECTION_INVENTORY_CAP, PROJECTION_INVENTORY_TABLE_COLLECTIVES,
    PROJECTION_INVENTORY_TABLE_CONTENT, PROJECTION_INVENTORY_TABLE_HUMANS,
    PROJECTION_INVENTORY_TABLE_PARTICIPATIONS, PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS,
};
use crate::services::provide_loop_status::ProvideLoopState;
use crate::views::{ProjectionInventoryPayload, ViewFederationRequest, ViewKind};

/// Per-tick cap for the sweep-driven witness-bootstrap authoring step (GAP 1.5).
/// Keeps conductor load bounded on a large seeded corpus: a ~6k un-witnessed
/// corpus greens over ~30 ticks rather than storming a saturated conductor in a
/// single sweep (the F-T19 evidence — adam's conductor already sits at its
/// read-pool ceiling). Do not raise without weighing conductor saturation.
const WITNESS_MAX_PER_TICK: i64 = 200;

// `WITNESS_ITEM_DELAY` (25ms per item) was DELETED by L1 (head-plane
// trust-gradient program, 2026-08-08). It was vestigial in both shapes it had:
// inside `adopt_deferred_heads`'s `for_each_concurrent` it was 5s/tick of pure
// sleep that protected nothing (the concurrency bound is the throttle), and in
// the sequential witness sweeps it added ~25ms to conductor WRITES that already
// cost 0.4–1s each — ~3–6% of spacing standing in for real backpressure
// awareness. What replaces it is a CLOSED LOOP, not another guessed constant:
// `reconcile_rails::AdaptiveBatchBudget` reads the conductor's own queue-wait
// and shrinks the ask. The witness sweeps keep their two REAL bounds
// (`HealPacing::witness_max_per_tick` and `witness_sweep_budget`).

/// Wall-clock budget for one witness sweep. `HcClient::call_zome` awaits with no
/// timeout of its own, so a hung/stuck conductor call would otherwise hold the
/// heal leg's single-flight guard forever (the RAII `HealFlag` covers panic and
/// cancellation, but not an infinite await). Bounding the whole sweep releases
/// the guard normally on the worst case and resumes next tick (the sweep is
/// idempotent). Sized for `WITNESS_MAX_PER_TICK` (200) conductor round-trips on
/// a healthy node with generous latency headroom.
const WITNESS_SWEEP_BUDGET: Duration = Duration::from_secs(120);

/// Per-sweep retry budget for conductor-can't-see-it gaps. A gap that the
/// conductor still can't resolve after this many sweeps drops out (it is almost
/// certainly an id this DHT view legitimately does not carry — a foreign-app or
/// not-yet-gossiped entry). The next sweep that re-discovers it from a peer
/// resets nothing; the failed-count persists for the life of THIS tracker, but
/// the tracker is rebuilt each sweep, so a transient miss self-heals.
pub(crate) const MAX_RETRIES: u32 = 3;

/// The WALL-CLOCK dormancy schedule a retry-exhausted [`MissLedger`] entry is
/// held under: where the ladder starts, and how far it may climb.
///
/// ## Why wall-clock, and not sweeps (the 2026-09-20 defect)
///
/// The predecessor counted SWEEPS (`MISS_READMIT_SWEEPS = 12`) and documented
/// itself as "~1h of dormancy at the default 300s tick". The household mesh
/// ticks every 30s, so the same 12 sweeps came to ~6 minutes: the designed
/// hourly retry became a ~7-minute one, and the harness measured a system that
/// re-asked its conductor ten times more eagerly than production does. A
/// cadence-dependent cooldown cannot be reasoned about from either side — the
/// operator reads the production number and the test rig produces a different
/// one. Wall-clock reads the same on every cadence.
///
/// ## Why the ladder lengthens
///
/// The flat schedule never learned. An id exhausted against UNCHANGED evidence
/// for the tenth time was re-admitted exactly as eagerly as one exhausted for
/// the first, so a settled node paid a constant stream of round-trips for a
/// stale set that only ever grows with history (measured: ~133 REA commitments
/// peers advertise and the own conductor cannot see, re-read forever). Doubling
/// spends attention where it can still pay.
///
/// ## Why it is capped
///
/// Because exhaustion must stay TEMPORARY — see the honesty clause on
/// [`Admission::Exhausted`]. Unbounded doubling would become a silent
/// write-off in everything but name. At the cap the id is still re-asked, just
/// on the ceiling period, so an id the DHT eventually gossips to this conductor
/// is still picked up with no operator action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DormancySchedule {
    base: Duration,
    cap: Duration,
}

impl DormancySchedule {
    /// `cap` is clamped up to `base`: a ceiling below the first rung would
    /// SHORTEN dormancy, which is the one thing a ceiling must never do.
    pub fn new(base: Duration, cap: Duration) -> Self {
        Self {
            base,
            cap: cap.max(base),
        }
    }

    /// Source the schedule from the runtime-config registry
    /// (`MISS_DORMANCY_BASE_SECONDS` / `MISS_DORMANCY_CAP_SECONDS`). Read once
    /// per sweep by [`run_discovery`], so an operator flip reaches a RUNNING
    /// node rather than waiting for a pod roll.
    pub fn from_config() -> Self {
        Self::new(
            crate::config::miss_dormancy_base_window(),
            crate::config::miss_dormancy_cap_window(),
        )
    }

    /// The UNJITTERED rung for the `nth` consecutive exhaustion (1-based):
    /// `base` doubled `nth - 1` times, capped. This is the ladder's arithmetic
    /// and the value the `rung` label reads; the window an id is actually held
    /// for is [`Self::window_for_id`].
    ///
    /// A zero `base` is the documented OFF switch — it yields zero dormancy at
    /// every rung, so an exhausted id is re-admitted immediately.
    fn window_for(self, nth: u32) -> Duration {
        self.uncapped_rung(nth).min(self.cap)
    }

    /// `base` doubled `nth - 1` times, stopping once it reaches the cap but
    /// NOT clamped to it — the value the jitter lengthens before the clamp.
    fn uncapped_rung(self, nth: u32) -> Duration {
        if self.base.is_zero() {
            return Duration::ZERO;
        }
        let mut window = self.base;
        // Bounded by construction: `cap >= base > 0`, so the break fires within
        // log2(cap/base) steps. The `min(64)` is belt-and-braces against a
        // pathological `nth`, never the live exit.
        for _ in 1..nth.min(64) {
            if window >= self.cap {
                break;
            }
            window = window.saturating_mul(2);
        }
        window
    }

    /// The window `id` is held for on its `nth` consecutive exhaustion: the
    /// rung LENGTHENED by a deterministic 0–50% spread keyed on `(id, nth)`,
    /// then clamped to the cap.
    ///
    /// ## Why spread (the 2026-10-12 cohort burst)
    ///
    /// A stale set is discovered in one sweep, so every id in it exhausts in
    /// the same sweep, goes dormant at the same instant, and — on an identical
    /// window — lapses at the same instant. Measured on the household at
    /// production gossip cadence: 796 / 914 / 1316 REA ids re-admitted inside
    /// one 300 s window, every one of them a conductor read in the same ~90 s.
    /// Spreading each id's window over `[rung, 1.5 × rung]` turns that
    /// synchronized burst into a trickle across the window, and because the
    /// next dormancy starts from the (spread) lapse, the cohort stays spread.
    ///
    /// It only ever LENGTHENS (never sooner than the rung), the cap remains the
    /// ceiling (jitter is applied before the clamp), and it is a pure function
    /// of `(id, nth)` — no RNG, no clock — so a test and a restart compute the
    /// same window.
    ///
    /// RUNG 1 IS NOT SPREAD. Its window is exactly `base` for every id, so the
    /// documented first-rung contract (identical to the pre-ladder cadence;
    /// content arriving just after a first exhaustion waits no longer than it
    /// always did) is unchanged. The measured burst was rung 2; spreading from
    /// rung 2 up is enough to de-synchronize a cohort for every later lapse.
    fn window_for_id(self, id: &str, nth: u32) -> Duration {
        if nth <= 1 {
            return self.window_for(nth);
        }
        let rung = self.uncapped_rung(nth);
        let spread = rung.mul_f64(f64::from(dormancy_spread_permille(id, nth)) / 1000.0);
        rung.saturating_add(spread).min(self.cap)
    }
}

/// Deterministic spread in `0..=500` permille for `(id, nth)` — FNV-1a 64, a
/// stable hash with no per-process keying (unlike `DefaultHasher`, whose output
/// the standard library does not promise across releases).
fn dormancy_spread_permille(id: &str, nth: u32) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.as_bytes().iter().chain(nth.to_le_bytes().iter()) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (h % 501) as u32
}

impl Default for DormancySchedule {
    fn default() -> Self {
        Self::new(
            Duration::from_secs(crate::config::DEFAULT_MISS_DORMANCY_BASE_SECONDS),
            Duration::from_secs(crate::config::DEFAULT_MISS_DORMANCY_CAP_SECONDS),
        )
    }
}

/// The ladder rung a re-admission came off, as a CLOSED label vocabulary for
/// `elohim_projection_reconcile_miss_readmissions_total{rung}`. Bounded
/// cardinality (6) by construction — the rung count is unbounded, the labels
/// are not.
fn readmission_rung_label(exhaustions: u32, window: Duration, cap: Duration) -> &'static str {
    if window >= cap {
        return "capped";
    }
    match exhaustions {
        0 | 1 => "1",
        2 => "2",
        3 => "3",
        4 => "4",
        _ => "5+",
    }
}

/// Book one re-admission against its ladder rung. A free fn rather than a
/// method so [`MissLedger::admit_at`] can hold a `&mut` into `streams` and one
/// into `readmissions` at the same time (field-level borrow split).
fn record_readmission(
    readmissions: &mut std::collections::HashMap<
        &'static str,
        std::collections::BTreeMap<&'static str, usize>,
    >,
    stream: &'static str,
    exhaustions: u32,
    window: Duration,
    cap: Duration,
) {
    let rung = readmission_rung_label(exhaustions, window, cap);
    *readmissions
        .entry(stream)
        .or_default()
        .entry(rung)
        .or_insert(0) += 1;
}

/// Per-stream ceiling on ledger entries. Bounds the memory a hostile or merely
/// huge peer inventory can pin: past the cap new ids are admitted WITHOUT being
/// recorded (fail-open — the pre-ledger behaviour), never dropped.
const MISS_LEDGER_CAP: usize = 100_000;

/// Whether a gap id may be enqueued for heal this sweep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// Enqueue it — the retry budget has room (or fresh evidence re-admitted it).
    Retry,
    /// Retry budget spent against UNCHANGED evidence — do not enqueue this sweep.
    ///
    /// A BOUNDED-WORK CONCESSION, not an adjudication. The honest claim is only
    /// this: *our own* conductor has been asked `MAX_RETRIES` times and nothing
    /// new has been advertised since, so asking again this sweep is very likely
    /// to cost a round-trip and learn nothing. That is a statement about our
    /// budget, not about the id.
    ///
    /// It deliberately does NOT mean the id is unresolvable, and nothing here
    /// may treat it as proven-absent. The full-arc law says a local `get` miss
    /// means gossip has not delivered the record, NOT that no record exists —
    /// the scope note on `head_adoption.rs`'s `LocalResolve`/`Answer` split
    /// (~:751-766) carries the assumption verbatim: a non-present answer
    /// forecloses the local-adopt arm and nothing more; it must never author,
    /// delete, tombstone, or otherwise assert network-wide absence.
    ///
    /// Real adjudication would need a PEER-CONFIRMED answer (ask the peers that
    /// advertised it whether they can still serve it), which is a designed
    /// follow-up and is NOT implemented here. Until it is, the DORMANCY is what
    /// keeps the concession honest, and it is a schedule rather than a flat
    /// window ([`DormancySchedule`]):
    ///
    /// - the first exhaustion holds the id for the BASE window (wall-clock,
    ///   default 1h — read from the clock, never counted in sweeps, so the
    ///   schedule means the same thing at a 30s tick and a 300s one);
    /// - each FURTHER exhaustion against unchanged evidence doubles that, up to
    ///   the CAP (default 24h), because evidence that has not moved in ten
    ///   rounds is less likely to move in the eleventh;
    /// - the cap is a ceiling, not a terminus. At the cap the id is still
    ///   re-admitted, still asked, still healable — for the life of the process
    ///   and then again after a restart. Nothing here ever stops asking.
    ///
    /// Changed evidence short-circuits the whole schedule: it re-admits the id
    /// on the very next sweep AND resets the ladder to its first rung, because
    /// the claim being advertised now is not the claim we gave up on. Every
    /// re-admission is metered on
    /// `elohim_projection_reconcile_miss_readmissions_total{stream,rung}`, so
    /// "exhaustion is always temporary" is a series an operator can read rather
    /// than a sentence in this doc comment.
    Exhausted,
}

/// Decide whether this sweep may advertise the local head-corpus digest.
///
/// The rollout flag and the DHT-witness readiness gate are deliberately
/// independent: enabling T5 authorizes the additive wire field, but a bulk-seed
/// amber window still abstains until the digest represents the whole
/// distribution-safe corpus rather than a moving anchored subset.
pub fn advertised_head_corpus_digest(
    enabled: bool,
    readiness: &crate::db::content_diesel::HeadCorpusDigestReadiness,
) -> Option<String> {
    match (enabled, readiness) {
        (true, crate::db::content_diesel::HeadCorpusDigestReadiness::Ready { digest, .. }) => {
            Some(digest.clone())
        }
        (false, _) | (true, crate::db::content_diesel::HeadCorpusDigestReadiness::Amber { .. }) => {
            None
        }
    }
}

/// One in-flight dormancy: when the entry went dormant, and for how long.
///
/// Wall-clock by construction — there is no sweep counter to drift with the
/// cadence, so a node ticking every 30s and one ticking every 300s hold an id
/// back for exactly the same amount of TIME.
#[derive(Debug, Clone, Copy)]
struct Dormancy {
    since: std::time::Instant,
    /// The (spread) window the id is actually held for.
    window: Duration,
    /// The unjittered rung it went dormant on — what the `rung` label reads,
    /// so the spread never moves an id into the `capped` series early.
    rung_window: Duration,
}

impl Dormancy {
    fn elapsed(&self, now: std::time::Instant) -> Duration {
        now.saturating_duration_since(self.since)
    }

    fn lapsed(&self, now: std::time::Instant) -> bool {
        self.elapsed(now) >= self.window
    }
}

#[derive(Debug, Clone)]
struct MissEntry {
    /// Sweeps this id has been a gap under `evidence`.
    misses: u32,
    /// The peer-advertised claim that made it a gap (content/REA: the advertised
    /// anchor; collectives: the cid). A DIFFERENT claim is new evidence and
    /// re-admits the id immediately.
    evidence: String,
    /// CONSECUTIVE exhaustions under the current `evidence` — the ladder rung
    /// [`DormancySchedule::window_for`] reads. Reset to 0 by new evidence (a
    /// different claim starts its own ladder) and dropped entirely by
    /// [`MissLedger::resolved`].
    exhaustions: u32,
    /// Set while the id is being held back; `None` while it is spending
    /// attempts. Cleared the sweep its window lapses.
    dormant: Option<Dormancy>,
    /// Whether the id was classified DIVERGENT (vs a plain absence gap) the last
    /// time it was admitted under the current `evidence`. Backs the persistent
    /// `elohim_projection_reconcile_known_divergent{stream}` gauge — see
    /// [`MissLedger::divergent_tracked`].
    divergent: bool,
    /// A dormancy lapsed and re-admitted this id for ONE read that has not yet
    /// been EXECUTED. While set, every admit returns `Retry` (the allowance is
    /// held, not spent), up to [`MAX_OWED_REOFFERS`]; a [`ReadReceipts`]
    /// receipt clears it, and only then can the next admit send the id back to
    /// dormancy.
    owed_read: bool,
    /// Consecutive sweeps the owed read was offered again without executing.
    owed_reoffers: u32,
}

/// How many consecutive sweeps an owed re-admission read may be offered again
/// without executing before the id returns to dormancy as if read.
///
/// 8 because it is long enough to ride out a transient (a saturated read pool,
/// a single-flight heal overrunning a few ticks) and short enough that the
/// ladder takes over well inside the first rung on every cadence: 8 × 30 s =
/// 4 min on the household (rung 1 = 360 s), 8 × 300 s = 40 min in production
/// (rung 1 = 3600 s). Past it, re-offering is a per-sweep hot loop against a
/// leg that keeps shedding the id; dormancy is the honest place to wait.
pub const MAX_OWED_REOFFERS: u32 = 8;

/// Did a heal read's final `Err` come back FROM the conductor (it answered, or
/// the call was in flight when it timed out), rather than from a local refusal
/// before anything was dispatched?
///
/// Excluded — the conductor was NEVER asked:
/// - an admission-gate shed (`conductor_admission::is_admission_shed`): the
///   permit wait expired (`hc_client.rs` `admit`, reached from `call_zome_timed`
///   ~:1218 and `call_zome_imagodei` ~:1019; shed built at
///   `conductor_admission.rs` ~:382), and `call_with_retry`'s "parked on the
///   chain write gate, never dispatched" timeout, which carries the same marker;
/// - the admission permit pool closed — `Conductor("conductor admission: …")`
///   (`conductor_admission.rs` ~:375);
/// - no imagodei cell provisioned — `NotFound("imagodei cell not provisioned …")`
///   (`hc_client.rs` ~:987);
/// - an input that never encodes into a call — `InvalidInput` (malformed
///   collective cid / membership action hash, `conductor_writes.rs` ~:162,
///   ~:281, ~:286 via ~:115 / ~:227) and `Internal` (payload encode failure).
///
/// Everything else counts as asked: `Conductor` from a failed zome call
/// (`HcClient::zome_call_failed`), `Serialization` of an answer that did not
/// decode, and `call_with_retry`'s synthetic per-attempt timeout — which can
/// only fire after admission, because every admission wait (1 s Background, 5 s
/// Interactive by default) is far shorter than the 25 s attempt timeout, so a
/// slow gate sheds first.
pub(crate) fn conductor_was_asked(err: &crate::error::StorageError) -> bool {
    use crate::error::StorageError as E;
    if crate::conductor_admission::is_admission_shed(err) {
        return false;
    }
    match err {
        E::Conductor(msg) => !msg.starts_with("conductor admission:"),
        E::NotFound(msg) => !msg.contains("cell not provisioned"),
        E::InvalidInput(_) | E::Internal(_) => false,
        _ => true,
    }
}

/// Receipt a completed heal read for an owed id — unless its `Err` was a local
/// refusal ([`conductor_was_asked`]).
pub(crate) fn receipt_read<T>(
    receipts: &ReadReceipts,
    stream: &'static str,
    id: &str,
    result: &Result<T, crate::error::StorageError>,
) {
    if result.as_ref().err().is_none_or(conductor_was_asked) {
        receipts.executed(stream, id);
    }
}

/// The heal-side half of the one-read re-admission allowance.
///
/// ## ALLOWANCE AT EXECUTION (the invariant)
///
/// A re-admission's single read is SPENT WHEN IT IS EXECUTED, not when the id
/// is admitted. Discovery only *offers* the read; the heal leg may never run it
/// — the leg's wall-clock budget or circuit can shed it, a batch can return it
/// `unattempted` or refuse it for backpressure, a pre-pass database failure can
/// end the leg before any conductor call, or the whole plan can be dropped
/// because an earlier heal is still in flight (`HealAction::SkipInFlight`).
/// Spending at admission would let any of those turn a lapse into zero reads and
/// a fresh dormancy, so repeated shedding could starve an id forever while
/// `miss_readmissions_total` kept counting.
///
/// "Executed" means the conductor was ASKED about this id and the read
/// COMPLETED — `Ok(Some)`, `Ok(None)`, or an `Err` after `call_with_retry`
/// gave up — and each heal leg reports it at that call site
/// ([`Self::executed`]), never from a tracker transition (a tracker can drop an
/// id without a read, and keep one pending after a read).
///
/// ONE DELIBERATE EXCEPTION — a REPLAYED verdict ([`Self::replayed`]). An id
/// settled from a remembered verdict against unchanged evidence (REA's
/// `rea_verdict_backoff`, content's `heal_backoff` missing replay) issues no
/// conductor read, yet CONSUMES the allowance: the lapse's question is answered
/// by a verdict the conductor gave inside the replay window, and the next lapse
/// asks again. Replays vs reads read off
/// `elohim_projection_heal_outcomes_total{outcome="refused_deferred"|"missing_deferred"}`
/// against `{outcome="missing"}` (and `elohim_rea_heal_refused_skipped_total`).
///
/// Unexecuted offers are bounded: after [`MAX_OWED_REOFFERS`] consecutive
/// sweeps the id returns to dormancy as if read
/// (`elohim_projection_reconcile_miss_owed_expired_total`; each re-offer is on
/// `..._miss_owed_reoffers_total`). Receipts travel back through a shared sink
/// and are absorbed at the start of the next discovery, so the discovery loop
/// stays the ledger's only owner.
#[derive(Debug, Clone, Default)]
pub struct ReadReceipts {
    /// Ids owed their one re-admission read when this plan was built. Only
    /// these are reported back — the sink is bounded by the owed set, not by
    /// the sweep's whole gap list.
    owed: std::collections::HashMap<&'static str, std::collections::HashSet<String>>,
    sink: std::sync::Arc<std::sync::Mutex<Vec<(&'static str, String)>>>,
}

impl ReadReceipts {
    /// The conductor was asked about `id` and the read completed. A no-op for
    /// an id that owes no re-admission read.
    pub fn executed(&self, stream: &'static str, id: &str) {
        self.consume(stream, id);
    }

    /// `id` was settled from a remembered verdict against unchanged evidence —
    /// the deliberate exception that also consumes the allowance (see the type
    /// docs).
    pub fn replayed(&self, stream: &'static str, id: &str) {
        self.consume(stream, id);
    }

    fn consume(&self, stream: &'static str, id: &str) {
        if !self.owed.get(stream).is_some_and(|owed| owed.contains(id)) {
            return;
        }
        if let Ok(mut sink) = self.sink.lock() {
            sink.push((stream, id.to_string()));
        }
    }
}

/// Per-sweep, per-stream miss-ledger observability, folded into the arm's
/// existing roll-up line instead of a per-id log that nobody can read.
///
/// The dormant arm used to be SILENT: an id held back produced no line at any
/// level above `debug`, so a node quietly paying ~80 conductor calls/min for a
/// set it had already given up on looked, from the logs, like a node at rest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MissLedgerFacts {
    /// Ids currently held back (dormancy set and not yet lapsed).
    pub dormant: usize,
    /// Ids whose dormancy lapsed and were re-admitted since the last read.
    pub readmitted: usize,
    /// Owed re-admission reads offered again (previous offer unexecuted).
    pub owed_reoffered: usize,
    /// Owed reads that hit [`MAX_OWED_REOFFERS`] and went back to dormancy.
    pub owed_expired: usize,
    /// How long the longest-dormant id has been dormant right now.
    pub longest_dormancy: Duration,
    /// Re-admissions since the last read, by ladder rung
    /// ([`readmission_rung_label`]) — the label set for
    /// `elohim_projection_reconcile_miss_readmissions_total`.
    pub readmissions_by_rung: std::collections::BTreeMap<&'static str, usize>,
}

/// Cross-sweep miss counts for the reconcile arms — the thing that makes
/// `MAX_RETRIES` REAL.
///
/// ## Why this exists (the treadmill it kills)
///
/// Every arm rebuilds its [`GapTracker`] per sweep (the tracker is Category C
/// per-sweep state), so `GapTracker::exhausted_count` is structurally always 0
/// and `enqueue_missing`'s `>= max_retries` refusal can never fire across
/// sweeps. The visible consequence: ~1000 rows re-discovered and re-asked of the
/// conductor EVERY sweep forever (matthew logged ~151k `missing` heal outcomes in
/// 12h), and `elohim_projection_reconcile_exhausted` published 0 while the whole
/// backlog was, in fact, abandoned-and-retried.
///
/// This ledger is owned by the single discovery loop in `main.rs` alongside
/// [`InventoryWindow`] — one owner, no lock — and threaded `&mut` into each
/// discovery arm. It is deliberately NOT inside `GapTracker`: the tracker's
/// per-sweep rebuild is correct (it is the sweep's work list); what was missing
/// is memory ACROSS sweeps.
///
/// ## Re-admission (why exhaustion is never a black hole)
///
/// - **New evidence** — a peer advertising a DIFFERENT anchor/cid for the id
///   resets its counter immediately AND drops it to the first rung of the
///   dormancy ladder. The thing we gave up on is not the thing being advertised
///   now, so it does not inherit the patience we had run out of.
/// - **Dormancy lapse** — the id is re-admitted for ONE read once its
///   WALL-CLOCK dormancy window elapses ([`DormancySchedule`]). The window
///   lengthens — doubling, spread 0–50% per id, capped — with each consecutive
///   exhaustion against unchanged evidence, so a stale set costs a settled node
///   less and less (one read per id per window) while never costing it nothing.
///
/// An id the ledger holds back is ADJUDICATED: it does not defeat convergence
/// (we have done what the substrate permits), but it never vanishes silently —
/// it stays in the divergence TOTAL and is published on
/// `elohim_projection_reconcile_exhausted`.
#[derive(Debug, Default)]
pub struct MissLedger {
    streams: std::collections::HashMap<&'static str, std::collections::HashMap<String, MissEntry>>,
    /// Re-admissions since the last [`Self::take_sweep_facts`], per stream, by
    /// ladder rung. Drained rather than summed so the counter the sweep
    /// publishes is honestly per-sweep.
    readmissions:
        std::collections::HashMap<&'static str, std::collections::BTreeMap<&'static str, usize>>,
    /// Owed-read re-offers / expiries since the last read, per stream.
    owed_flow: std::collections::HashMap<&'static str, (usize, usize)>,
    schedule: DormancySchedule,
    /// Execution receipts from the heal leg — see [`ReadReceipts`].
    receipts: std::sync::Arc<std::sync::Mutex<Vec<(&'static str, String)>>>,
}

impl MissLedger {
    /// The receipt handle for THIS sweep's plan: the ids currently owed their
    /// one re-admission read, and the sink the heal leg reports them into.
    pub fn read_receipts(&self) -> ReadReceipts {
        let owed = self
            .streams
            .iter()
            .filter_map(|(stream, entries)| {
                let ids: std::collections::HashSet<String> = entries
                    .iter()
                    .filter(|(_, e)| e.owed_read)
                    .map(|(id, _)| id.clone())
                    .collect();
                (!ids.is_empty()).then_some((*stream, ids))
            })
            .collect();
        ReadReceipts {
            owed,
            sink: self.receipts.clone(),
        }
    }

    /// Absorb every execution receipt the heal leg has reported since the last
    /// call. Run at the top of each discovery, before any admit.
    pub fn absorb_receipts(&mut self) {
        let drained = match self.receipts.lock() {
            Ok(mut sink) => std::mem::take(&mut *sink),
            Err(_) => return,
        };
        for (stream, id) in drained {
            self.read_executed(stream, &id);
        }
    }

    /// The owed re-admission read for `id` was EXECUTED: the allowance is spent,
    /// and the next admit under unchanged evidence returns it to dormancy.
    pub fn read_executed(&mut self, stream: &'static str, id: &str) {
        if let Some(e) = self.streams.get_mut(stream).and_then(|m| m.get_mut(id)) {
            e.owed_read = false;
        }
    }

    /// Reads the CURRENT admission round grants `id`: 1 while it holds a
    /// re-admission allowance, otherwise the full `MAX_RETRIES`. For the
    /// adjudication log, which used to claim `MAX_RETRIES` regardless.
    pub fn granted_reads(&self, stream: &'static str, id: &str) -> u32 {
        match self.streams.get(stream).and_then(|m| m.get(id)) {
            Some(e) if e.owed_read => 1,
            _ => MAX_RETRIES,
        }
    }

    /// A ledger on the compile-time default schedule. Production re-sources it
    /// from the runtime-config registry each sweep ([`Self::set_schedule`]).
    pub fn new() -> Self {
        Self {
            schedule: DormancySchedule::default(),
            ..Default::default()
        }
    }

    /// A ledger on an explicit schedule — the seam tests use to pin the ladder
    /// without touching the process-wide registry (the parallel-test flake this
    /// crate has already paid for once; see `heal_backoff::should_replay`).
    pub fn with_schedule(schedule: DormancySchedule) -> Self {
        Self {
            schedule,
            ..Default::default()
        }
    }

    /// Re-source the dormancy schedule. Called once per sweep by
    /// [`run_discovery`], which is what makes `MISS_DORMANCY_BASE_SECONDS` /
    /// `MISS_DORMANCY_CAP_SECONDS` honestly HOT rather than boot-only.
    ///
    /// Already-dormant entries keep the window they went dormant under; a new
    /// schedule applies to the next rung each of them computes. Re-arming live
    /// dormancies would let a repeated flip hold an id forever, which is the one
    /// thing the ladder must not be able to do.
    pub fn set_schedule(&mut self, schedule: DormancySchedule) {
        self.schedule = schedule;
    }

    /// Record that `id` is STILL a gap this sweep, under `evidence`, and decide
    /// whether it may be enqueued. `divergent` is this sweep's classification of
    /// the id (anchor-divergent vs a plain absence) — see
    /// [`MissLedger::divergent_tracked`].
    pub fn admit(
        &mut self,
        stream: &'static str,
        id: &str,
        evidence: &str,
        divergent: bool,
    ) -> Admission {
        self.admit_at(std::time::Instant::now(), stream, id, evidence, divergent)
    }

    /// [`Self::admit`] with the clock INJECTED — the dormancy schedule is
    /// wall-clock, so this is the seam that lets its whole ladder be proven
    /// without a single `sleep`.
    pub fn admit_at(
        &mut self,
        now: std::time::Instant,
        stream: &'static str,
        id: &str,
        evidence: &str,
        divergent: bool,
    ) -> Admission {
        let schedule = self.schedule;
        // Field-level borrow split: `streams` and `readmissions` are disjoint.
        let entries = self.streams.entry(stream).or_default();
        let readmissions = &mut self.readmissions;
        let owed_flow = &mut self.owed_flow;
        match entries.get_mut(id) {
            None => {
                if entries.len() >= MISS_LEDGER_CAP {
                    // Fail-open: an un-recorded id behaves exactly as it did
                    // before this ledger existed (retried every sweep).
                    return Admission::Retry;
                }
                entries.insert(
                    id.to_string(),
                    MissEntry {
                        misses: 1,
                        evidence: evidence.to_string(),
                        exhaustions: 0,
                        dormant: None,
                        divergent,
                        owed_read: false,
                        owed_reoffers: 0,
                    },
                );
                Admission::Retry
            }
            Some(e) => {
                if e.evidence != evidence {
                    // New evidence — this is not the claim we gave up on.
                    // Reclassify from scratch: the divergent bit belongs to the
                    // evidence being adjudicated, not to a stale claim, and the
                    // ladder rung belongs to it just as much.
                    e.evidence = evidence.to_string();
                    e.misses = 1;
                    e.exhaustions = 0;
                    e.dormant = None;
                    e.divergent = divergent;
                    e.owed_read = false;
                    e.owed_reoffers = 0;
                    return Admission::Retry;
                }
                // Same evidence: this sweep's classification may UPGRADE the
                // entry from gap to divergent (an id first seen as a plain
                // absence can be reclassified divergent once a local anchor
                // lands under the SAME peer claim) but never silently downgrade
                // a divergence the ledger already knows about — the peer's
                // claim has not changed, so what made it divergent still holds.
                e.divergent = e.divergent || divergent;

                if let Some(dormancy) = e.dormant {
                    if !dormancy.lapsed(now) {
                        return Admission::Exhausted;
                    }
                    // The rung lapsed. Exhaustion was always temporary; this is
                    // where that promise is kept, and metered.
                    // ONE READ PER RE-ADMISSION. The re-admitted id gets a
                    // budget of exactly one read, not `MAX_RETRIES`: a lapse
                    // asks a single question — "has gossip delivered it yet?" —
                    // and one own-conductor read answers it. The full budget
                    // exists to ride out transients while a claim is FRESH;
                    // this claim already spent it against unchanged evidence,
                    // and transient faults inside the one read are still ridden
                    // out by `call_with_retry`. Spending three reads per lapse
                    // only tripled the cost of a stale set (measured
                    // 2026-10-12: Background `get_rea_commitment` = 3 ×
                    // re-admissions, exactly). New evidence and `resolved()`
                    // still grant the full budget. Because this read IS the last
                    // granted attempt, `budget_spent` is true for it, so a
                    // divergent id is adjudicated on it rather than marked
                    // failed against a budget that is already gone. The read is
                    // OWED until executed — see [`ReadReceipts`].
                    e.dormant = None;
                    e.misses = MAX_RETRIES;
                    e.owed_read = true;
                    e.owed_reoffers = 0;
                    record_readmission(
                        readmissions,
                        stream,
                        e.exhaustions,
                        dormancy.rung_window,
                        schedule.cap,
                    );
                    return Admission::Retry;
                }

                if e.owed_read {
                    if e.owed_reoffers < MAX_OWED_REOFFERS {
                        // The one re-admission read was offered but not
                        // executed (shed, refused, unattempted, or its plan
                        // dropped): offer it again. Not a new re-admission —
                        // the counter booked it once.
                        e.owed_reoffers += 1;
                        owed_flow.entry(stream).or_default().0 += 1;
                        return Admission::Retry;
                    }
                    // Bounded: go back to dormancy as if read, on the next rung.
                    e.owed_read = false;
                    e.owed_reoffers = 0;
                    owed_flow.entry(stream).or_default().1 += 1;
                }
                if e.misses >= MAX_RETRIES {
                    e.exhaustions = e.exhaustions.saturating_add(1);
                    let rung_window = schedule.window_for(e.exhaustions);
                    let window = schedule.window_for_id(id, e.exhaustions);
                    if window.is_zero() {
                        // Dormancy DISABLED (base 0) — the documented OFF
                        // switch. Re-admit immediately rather than recording a
                        // zero-length hold nobody could observe.
                        e.misses = 1;
                        record_readmission(
                            readmissions,
                            stream,
                            e.exhaustions,
                            window,
                            schedule.cap,
                        );
                        return Admission::Retry;
                    }
                    e.dormant = Some(Dormancy {
                        since: now,
                        window,
                        rung_window,
                    });
                    return Admission::Exhausted;
                }
                e.misses = e.misses.saturating_add(1);
                Admission::Retry
            }
        }
    }

    /// Drain this sweep's miss-ledger facts for `stream` — dormant population,
    /// re-admissions (by rung) since the last read, and the longest dormancy
    /// currently standing.
    ///
    /// READ-AND-CLEAR for the re-admission halves, a plain read for the dormancy
    /// halves: the counter must be per-sweep or it double-counts, while the
    /// population is a level, not a flow.
    pub fn take_sweep_facts(&mut self, stream: &'static str) -> MissLedgerFacts {
        self.take_sweep_facts_at(std::time::Instant::now(), stream)
    }

    /// [`Self::take_sweep_facts`] with the clock injected.
    pub fn take_sweep_facts_at(
        &mut self,
        now: std::time::Instant,
        stream: &'static str,
    ) -> MissLedgerFacts {
        let readmissions_by_rung = self.readmissions.remove(stream).unwrap_or_default();
        let readmitted = readmissions_by_rung.values().sum();
        let (owed_reoffered, owed_expired) = self.owed_flow.remove(stream).unwrap_or_default();
        let (dormant, longest_dormancy) = self
            .streams
            .get(stream)
            .map(|entries| {
                entries
                    .values()
                    .filter_map(|e| e.dormant.filter(|d| !d.lapsed(now)))
                    .fold((0usize, Duration::ZERO), |(n, longest), d| {
                        (n + 1, longest.max(d.elapsed(now)))
                    })
            })
            .unwrap_or((0, Duration::ZERO));
        MissLedgerFacts {
            dormant,
            readmitted,
            owed_reoffered,
            owed_expired,
            longest_dormancy,
            readmissions_by_rung,
        }
    }

    /// Whether `id`'s cross-sweep retry budget is SPENT under its CURRENT
    /// evidence — i.e. the [`Self::admit`] that just returned [`Admission::Retry`]
    /// granted the LAST attempt this ledger will allow before the id goes
    /// dormant for [`MISS_READMIT_SWEEPS`].
    ///
    /// False for an id the ledger does not hold: past [`MISS_LEDGER_CAP`] ids are
    /// admitted WITHOUT being recorded (fail-open), and an id with no recorded
    /// budget has spent nothing, so it is never adjudicated on this basis.
    pub fn budget_spent(&self, stream: &'static str, id: &str) -> bool {
        self.streams
            .get(stream)
            .and_then(|entries| entries.get(id))
            .map(|e| e.misses >= MAX_RETRIES)
            .unwrap_or(false)
    }

    /// `id` is no longer a gap (in-sync, or absent-local and thus another
    /// plane's job) — forget it, so a later relapse starts from a clean budget.
    pub fn resolved(&mut self, stream: &'static str, id: &str) {
        if let Some(entries) = self.streams.get_mut(stream) {
            entries.remove(id);
        }
    }

    /// Ids currently tracked for `stream` (observability / test assertion) —
    /// the TOTAL, gap-only plus divergent. Backs
    /// `elohim_projection_reconcile_known_gaps{stream}` (this minus
    /// [`Self::divergent_tracked`]).
    pub fn tracked(&self, stream: &'static str) -> usize {
        self.streams.get(stream).map(|e| e.len()).unwrap_or(0)
    }

    /// Ids currently tracked for `stream` that are classified DIVERGENT (see
    /// [`MissEntry::divergent`]) — the persistent, cross-sweep counterpart to
    /// the per-sweep `elohim_projection_reconcile_divergent{stream}` gauge.
    ///
    /// Unlike that per-sweep gauge (a rotating-page sample: window = 2000-row
    /// page, ~3 sweeps/rotation), this reflects the POD-STATE ledger, so it is
    /// drain-readable — does the known divergent set actually shrink over
    /// time, not just this page's slice of it. Publishes as
    /// `elohim_projection_reconcile_known_divergent{stream}`; the honesty
    /// bound is the same as the ledger's: the union is complete only after one
    /// full window rotation, and a resolved id's removal lags by one rotation
    /// too (see [`Self::resolved`]).
    pub fn divergent_tracked(&self, stream: &'static str) -> usize {
        self.streams
            .get(stream)
            .map(|e| e.values().filter(|entry| entry.divergent).count())
            .unwrap_or(0)
    }
}

/// Per-peer deadline for a single `ProjectionInventory` federation request.
pub(crate) const PEER_TIMEOUT: Duration = Duration::from_secs(10);

// ── Heal-leg pacing (the saturated-conductor cure) ──────────────────────────
//
// The incident: adam (shem node) sits on a saturated conductor with steady
// ~1/min WS-timeout zome calls (1.5–1.8× matthew's rate). The heal leg is
// single-flight and, pre-fix, UNBOUNDED — it walked every pending row calling
// the conductor with no per-row retry and no per-leg wall-clock bound. On a
// slow conductor one leg could grind for hours (1,956 content rows × a ~60s WS
// timeout each), so the leg never recycled: the next discovery tick found the
// leg still in flight (`SkipInFlight`) and the small REA backlog (62 rows) that
// COULD have landed was starved behind the content queue. Result: rea_local_total
// stuck at 0 for 3h while matthew (healthy conductor) healed the same backlog.
//
// The cure is three-part, all bounded and observable:
//   1. Per-row transient retry — a WS timeout on ONE row gets a bounded in-leg
//      retry (timeout-class errors only) so an intermittently-saturated conductor
//      lands rows it would otherwise drop for the whole sweep.
//   2. Per-leg wall-clock budget — each arm processes rows until its budget
//      elapses, then YIELDS the single-flight guard so the leg recycles every
//      sweep instead of one multi-hour grind. Un-attempted rows are re-discovered
//      next sweep (the tracker is per-sweep), so nothing is lost.
//   3. REA priority — REA heals FIRST with its own reserved budget, so its small
//      backlog is never starved behind the large content queue.

/// Bounded in-leg retry attempts for a transient (timeout-class) conductor error
/// on a single row. 2 retries ⇒ up to 3 attempts. A row that exhausts these stays
/// a `mark_failed` gap (re-discovered next sweep), exactly as before — the retry
/// only adds chances to catch a saturated conductor's free window WITHIN a sweep.
///
/// SCOPE (2026-07-29): these retries apply ONLY to an error the conductor
/// actually ANSWERED with (a websocket timeout it reported back). They are
/// deliberately NOT spent on our own synthetic per-attempt timeout — see
/// [`should_retry_attempt`].
const MAX_ROW_RETRIES: u32 = 2;

/// Per-attempt deadline for one heal conductor call. Deliberately TIGHTER than the
/// conductor client's own ~60s WS timeout: a wedged call is abandoned fast and
/// retried (or the next row attempted) rather than burning ~60s of the leg budget
/// on a single hung row. `HcClient::call_zome` has no timeout of its own.
///
/// 25s, not 15s (2026-08-16, with the extern-budget raise): it must outlast
/// `BATCH_EXTERN_BUDGET` (12s) PLUS one in-flight id's worst-case overshoot
/// (~10s read-permit acquire) — the coordinator checks its deadline per-id, so
/// a legitimately-working extern can run to budget + one saturated id before
/// returning partial results, and a caller timeout inside that window would
/// discard them. Pinned by
/// [`tests::the_extern_budget_outlasts_a_saturated_read_permit_acquire`].
pub(crate) const HEAL_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(25);

/// Stable marker embedded in the SYNTHETIC per-attempt timeout this module
/// manufactures when `tokio::time::timeout` elapses on a heal call. Used both to
/// BUILD that error and to RECOGNISE it in [`is_synthetic_attempt_timeout`], so
/// the two can never drift apart.
const HEAL_SYNTHETIC_TIMEOUT_MARKER: &str = "heal conductor call exceeded per-attempt timeout";

/// Consecutive NEVER-ANSWERED calls that OPEN the leg circuit and shed the
/// remainder of the leg. At the 25s per-attempt deadline a hung-call streak is
/// ~75s of leg budget spent proving the conductor is not answering; past that,
/// further rows only stack more abandoned-but-still-executing calls on it. A
/// dead-socket streak costs milliseconds instead of seconds and opens for the
/// same reason: the calls are not reaching a conductor at all.
const HEAL_CIRCUIT_TIMEOUT_THRESHOLD: u32 = 3;

/// In-leg retry backoff floor / span for a transient row (jittered in `[min, min+span)`).
const HEAL_BACKOFF_MIN: Duration = Duration::from_secs(2);
const HEAL_BACKOFF_SPAN: Duration = Duration::from_secs(3); // → 2–5s jittered

/// Per-leg wall-clock budget for the REA arm (small backlog, prioritized — runs
/// first with this reserved slice so it is never starved behind content).
const REA_LEG_BUDGET: Duration = Duration::from_secs(45);

/// Per-leg wall-clock budget for the content arm (the large backlog; recycles each
/// sweep so a saturated conductor lands SOME rows per tick instead of one grind).
const CONTENT_LEG_BUDGET: Duration = Duration::from_secs(120);

/// Per-leg wall-clock budget for the collectives arm. Runs LAST with the
/// smallest reserved slice: the collectives corpus is tiny (dozens of rows, one
/// conductor round-trip each) and the two arms ahead of it own the fleet's real
/// backlog — a generous budget here could only ever starve a future arm, never
/// help this one.
const COLLECTIVES_LEG_BUDGET: Duration = Duration::from_secs(30);

/// Per-leg wall-clock budget for the participations arm. Runs LAST, after the
/// collectives arm, with the same smallest reserved slice and for the same
/// reason: a household's membership corpus is a handful of rows, one conductor
/// round-trip each, and the arms ahead of it own the fleet's real backlog.
const PARTICIPATIONS_LEG_BUDGET: Duration = Duration::from_secs(30);

/// Injectable pacing for the heal legs (retry + budget). Defaults come from the
/// consts above; tests override with a fast profile (no real sleeps, generous
/// budgets) so the retry/outcome logic is exercised without wall-clock waits.
#[derive(Debug, Clone)]
pub struct HealPacing {
    pub max_row_retries: u32,
    pub attempt_timeout: Duration,
    pub backoff_min: Duration,
    pub backoff_span: Duration,
    pub rea_leg_budget: Duration,
    pub content_leg_budget: Duration,
    pub collectives_leg_budget: Duration,
    pub participations_leg_budget: Duration,
    /// Consecutive NEVER-ANSWERED calls (synthetic per-attempt timeout, or a
    /// dead/refused conductor socket) that shed the rest of a leg. `0` disables
    /// the circuit (never opens).
    pub circuit_timeout_threshold: u32,
    /// Per-tick candidate cap for the witness/adopt sweeps (folded here from the
    /// former free-standing `WITNESS_MAX_PER_TICK` const). **This number does
    /// not rise.** L1 collapses ROUND-TRIPS, never the slice — raising the cap
    /// is the forbidden move under the write-guard constraint.
    pub witness_max_per_tick: i64,
    /// Wall-clock budget for one witness/adopt sweep (folded here from the former
    /// `WITNESS_SWEEP_BUDGET` const). Authoritative over every other bound.
    pub witness_sweep_budget: Duration,
    /// IN-WASM deadline handed to the batch externs.
    ///
    /// STRICT ORDERING INVARIANT: this must stay strictly BELOW
    /// [`Self::attempt_timeout`]. The extern bounds itself from the inside and
    /// returns partial results; the caller-side timeout does not cancel anything
    /// (`HcClient::call_zome` has no cancellation), so a caller timeout that
    /// fired first would leave the conductor executing with nobody listening AND
    /// discard results it had already accumulated. Pinned by
    /// [`tests::the_attempt_timeout_stays_above_the_extern_budget`].
    pub batch_extern_budget: Duration,
    /// Concurrent BATCH conductor calls the head-plane arms may have in flight.
    ///
    /// **Two, down from the single-id fan-out of eight.** Each call now carries
    /// up to `AdaptiveBatchBudget::current()` ids, so holding the old fan-out
    /// would multiply the conductor's concurrent load by the batch size — the
    /// exact move the write-guard constraint forbids. Pinned by
    /// [`tests::the_batch_fanout_is_lower_than_the_single_id_fanout_it_replaces`].
    pub head_batch_fanout: usize,
}

/// Concurrent batch conductor calls per head-plane arm. See
/// [`HealPacing::head_batch_fanout`] for why this is 2 and not 8.
const HEAD_BATCH_FANOUT: usize = 2;

/// Metric label for the heads batch extern.
const HEAD_BATCH_EXTERN_HEADS: &str = "resolve_content_heads_local";
/// Metric label for the elections batch extern.
const HEAD_BATCH_EXTERN_ELECTIONS: &str = "resolve_canonical_elections";

/// PROCESS-WIDE AIMD batch-size state.
///
/// Process-wide, not per-sweep: the controller's whole job is to learn THIS
/// conductor's pressure across sweeps (adam converges small, matthew large under
/// the same constants). A per-sweep controller would re-learn from the floor
/// every 300s and never converge anywhere.
///
/// `Option` so the static can be `const`-constructed; a poisoned lock degrades
/// to the floor, which is the safe direction.
static HEAD_BATCH_BUDGET: std::sync::Mutex<
    Option<crate::p2p::reconcile_rails::AdaptiveBatchBudget>,
> = std::sync::Mutex::new(None);

/// The batch size to ask for on this sweep.
fn head_batch_budget_current() -> usize {
    HEAD_BATCH_BUDGET
        .lock()
        .map_or(crate::p2p::reconcile_rails::BATCH_SIZE_FLOOR, |mut g| {
            g.get_or_insert_with(crate::p2p::reconcile_rails::AdaptiveBatchBudget::default)
                .current()
        })
}

/// Fold one COMPLETED batch call into the controller.
///
/// Callers pass `resolution.admission_wait` (not `resolution.queue_wait` — see
/// [`crate::p2p::reconcile_rails::AdaptiveBatchBudget::observe`] for why the
/// latter is the wrong sign of signal) AND `resolution.unattempted.len()`: a
/// call whose tail the coordinator refused must not read as headroom — see
/// [`crate::p2p::reconcile_rails::AdaptiveBatchBudget::observe_batch_outcome`].
fn head_batch_budget_observe(admission_wait: Duration, unattempted: usize) {
    if let Ok(mut g) = HEAD_BATCH_BUDGET.lock() {
        g.get_or_insert_with(crate::p2p::reconcile_rails::AdaptiveBatchBudget::default)
            .observe_batch_outcome(admission_wait, unattempted);
    }
}

/// Fold a CALL-LEVEL FAILURE into the controller (multiplicative decrease).
///
/// Every `Err` arm of a batch call must reach this. Before it existed the
/// controller heard only from the `Ok` arm, so a conductor failing calls outright
/// left the batch size untouched — the loop could not shrink on its strongest
/// evidence.
fn head_batch_budget_penalize() {
    if let Ok(mut g) = HEAD_BATCH_BUDGET.lock() {
        g.get_or_insert_with(crate::p2p::reconcile_rails::AdaptiveBatchBudget::default)
            .observe_call_failure();
    }
}

/// PROCESS-LIFETIME batch resolver.
///
/// One per process, deliberately: the resolver LATCHES into single-id mode the
/// first time a conductor proves it cannot serve the batch externs, and that
/// latch is what makes "fall through once, log once, never retry-loop the batch"
/// true. A per-sweep resolver would re-probe the batch extern every 300s
/// forever on a pre-hot-swap conductor — the retry-loop the rule forbids.
static HEAD_BATCH_RESOLVER: std::sync::OnceLock<
    Arc<crate::services::head_batch_resolver::ConductorHeadBatchResolver>,
> = std::sync::OnceLock::new();

fn head_batch_resolver(
    hc: &Arc<HcClient>,
) -> &'static Arc<crate::services::head_batch_resolver::ConductorHeadBatchResolver> {
    HEAD_BATCH_RESOLVER.get_or_init(|| {
        Arc::new(crate::services::head_batch_resolver::ConductorHeadBatchResolver::new(hc.clone()))
    })
}

impl Default for HealPacing {
    fn default() -> Self {
        Self {
            max_row_retries: MAX_ROW_RETRIES,
            attempt_timeout: HEAL_ATTEMPT_TIMEOUT,
            backoff_min: HEAL_BACKOFF_MIN,
            backoff_span: HEAL_BACKOFF_SPAN,
            rea_leg_budget: REA_LEG_BUDGET,
            content_leg_budget: CONTENT_LEG_BUDGET,
            collectives_leg_budget: COLLECTIVES_LEG_BUDGET,
            participations_leg_budget: PARTICIPATIONS_LEG_BUDGET,
            circuit_timeout_threshold: HEAL_CIRCUIT_TIMEOUT_THRESHOLD,
            witness_max_per_tick: WITNESS_MAX_PER_TICK,
            witness_sweep_budget: WITNESS_SWEEP_BUDGET,
            batch_extern_budget: crate::services::head_batch_resolver::BATCH_EXTERN_BUDGET,
            head_batch_fanout: HEAD_BATCH_FANOUT,
        }
    }
}

impl HealPacing {
    /// Test profile: no backoff, a generous per-attempt timeout, and budgets large
    /// enough that a small test set never trips the yield (the retry/outcome logic
    /// is what these tests exercise, not the wall-clock bound).
    #[cfg(test)]
    fn test_fast() -> Self {
        Self {
            max_row_retries: 2,
            attempt_timeout: Duration::from_secs(30),
            backoff_min: Duration::ZERO,
            backoff_span: Duration::ZERO,
            rea_leg_budget: Duration::from_secs(3600),
            content_leg_budget: Duration::from_secs(3600),
            collectives_leg_budget: Duration::from_secs(3600),
            participations_leg_budget: Duration::from_secs(3600),
            // Circuit OFF by default in tests: the existing retry/outcome cases
            // drive deliberate timeout streaks and must not be shed mid-set. The
            // circuit's own tests opt in explicitly.
            circuit_timeout_threshold: 0,
            witness_max_per_tick: WITNESS_MAX_PER_TICK,
            witness_sweep_budget: Duration::from_secs(3600),
            // Kept STRICTLY below the 30s test `attempt_timeout` — the same
            // ordering the production profile holds, so the invariant test
            // covers both profiles rather than only the shipped one.
            batch_extern_budget: Duration::from_secs(4),
            head_batch_fanout: HEAD_BATCH_FANOUT,
        }
    }

    /// Jittered backoff in `[backoff_min, backoff_min + backoff_span)`. Dependency-
    /// free jitter from the wall clock's sub-second nanos (spreading concurrent
    /// retries across the fleet is the only property needed — not cryptographic
    /// randomness). A zero span (tests) yields exactly `backoff_min`.
    fn backoff(&self) -> Duration {
        let span_ms = self.backoff_span.as_millis() as u64;
        if span_ms == 0 {
            return self.backoff_min;
        }
        let jitter_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64)
            .unwrap_or(0)
            % span_ms;
        self.backoff_min + Duration::from_millis(jitter_ms)
    }
}

/// Marker for the conductor's OWN internal budget elapsing mid-call. Arrives as
/// verbatim text on two live shapes (matthew, 2026-08-15, ~45% of head-batch
/// calls during post-restart catch-up): `Source chain error: deadline has
/// elapsed` on a zome call, and `WasmError { error: Host("deadline has
/// elapsed") }` from `host_fn/get.rs`. The same string is already the
/// `PermitTimeout` discriminator in
/// [`crate::services::head_batch_resolver`]'s single-id fallback — this is the
/// heal leg's reading of the same signal, deliberately spelled the same way.
const CONDUCTOR_DEADLINE_ELAPSED_MARKER: &str = "deadline has elapsed";

/// Error texts meaning the call NEVER REACHED a conductor that could answer it:
/// the local storage↔conductor websocket is closed, or the connect was refused
/// or reset. susan's Loki signature (2026-07-31) is the canonical shape —
/// `Conductor error: Zome call failed: Websocket error: Websocket closed: No
/// connection`, twelve of them inside 3ms.
///
/// These are matched lower-cased, so entries must be lower-case.
const NEVER_ANSWERED_MARKERS: [&str; 6] = [
    "websocket closed",
    "connection closed",
    "connection refused",
    "connection reset",
    "no connection",
    "broken pipe",
];

/// How a failed conductor call is classified for pacing purposes.
///
/// The axis that matters is NOT "did this row fail" — it is **did the conductor
/// answer at all**, and if it answered, was the answer a busy signal. Those two
/// bits drive three different machines (in-leg retry, adopt-rescue routing, and
/// [`HealCircuit`]'s unresponsiveness streak), and before this enum existed they
/// were derived from one substring test for `"timeout"`, which collapsed a dead
/// socket into the same bucket as a decode error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConductorErrorClass {
    /// Our own admission gate shed the call: no permit inside the class bound,
    /// so **nothing was dispatched** (see
    /// [`crate::conductor_admission::is_admission_shed`]). Classified FIRST and
    /// separately from everything below because a shed is LOCAL backpressure and
    /// establishes nothing about the conductor's responsiveness — routing it as
    /// never-answered would let local capacity pressure open the circuit and
    /// shed a leg that a responsive conductor was serving fine.
    AdmissionShed,
    /// The conductor came back to us with a timeout of its own (`Websocket
    /// error: Timeout` — adam's steady ~1/min class). It is responsive and busy,
    /// so a bounded in-leg retry genuinely re-tries.
    AnsweredTimeout,
    /// The conductor came back to us having blown its OWN internal budget
    /// (`deadline has elapsed`). Semantically an answered timeout: the box is
    /// responsive (so the unresponsiveness streak must NOT count it) but this is
    /// a busy signal, not a verdict about the row — so it earns the same retry
    /// eligibility and adopt routing an answered timeout gets.
    DeadlineElapsed,
    /// No answer of any kind arrived: either our own synthetic per-attempt
    /// timeout (`tokio::time::timeout` elapsed on an uncancellable call) or a
    /// dead/refused local socket. This is exactly the streak [`HealCircuit`]
    /// exists to detect — the two shapes share the one property that matters,
    /// "the conductor never had a chance to answer."
    NeverAnswered,
    /// The conductor ANSWERED with a decode/logic/validation verdict. Responsive,
    /// and no free window will change the answer: no retry, no adopt, no streak.
    Other,
}

/// Classify one conductor error. Pure + total, so the three pacing machines can
/// be tested without a conductor.
///
/// Ordering is load-bearing: an admission shed and our synthetic per-attempt
/// timeout are BOTH [`StorageError::Timeout`] carrying a marker, so they are
/// recognised by marker before any text matching runs.
fn classify_conductor_error(err: &crate::error::StorageError) -> ConductorErrorClass {
    use crate::error::StorageError as E;
    // A shed never reached the conductor, but it is LOCAL pressure — keep it out
    // of the never-answered class (tripwire: `bccdc643b` routes sheds as pure
    // backpressure everywhere).
    if crate::conductor_admission::is_admission_shed(err) {
        return ConductorErrorClass::AdmissionShed;
    }
    if is_synthetic_attempt_timeout(err) {
        return ConductorErrorClass::NeverAnswered;
    }
    match err {
        // The explicit timeout variant is transient BY CONSTRUCTION: a bare
        // `Timeout` from any layer stays answered-timeout-shaped unless its text
        // says otherwise (pinned by
        // `synthetic_attempt_timeout_is_distinguished_from_an_answered_one`).
        E::Timeout(m) => {
            classify_conductor_error_text(m).unwrap_or(ConductorErrorClass::AnsweredTimeout)
        }
        // `Internal` is in this list because the batch resolver surfaces the
        // conductor's own `deadline has elapsed` through it.
        E::Conductor(m) | E::HolochainClient(m) | E::Connection(m) | E::Internal(m) => {
            classify_conductor_error_text(m).unwrap_or(ConductorErrorClass::Other)
        }
        _ => ConductorErrorClass::Other,
    }
}

/// Text-only half of [`classify_conductor_error`]. `None` = "no marker matched",
/// so each variant arm can pick its own default.
fn classify_conductor_error_text(msg: &str) -> Option<ConductorErrorClass> {
    let m = msg.to_ascii_lowercase();
    if NEVER_ANSWERED_MARKERS
        .iter()
        .any(|marker| m.contains(marker))
    {
        Some(ConductorErrorClass::NeverAnswered)
    } else if m.contains(CONDUCTOR_DEADLINE_ELAPSED_MARKER) {
        Some(ConductorErrorClass::DeadlineElapsed)
    } else if m.contains("timeout") || m.contains("timed out") {
        Some(ConductorErrorClass::AnsweredTimeout)
    } else {
        None
    }
}

/// True when a conductor error is a TRANSIENT class — the conductor's own
/// condition, not a verdict about the row — as opposed to a definitive miss
/// (`Ok(None)`, retried next SWEEP) or a decode/logic error (no free window will
/// fix it).
///
/// THREE classes qualify, not one (2026-08-15). The original predicate matched
/// only `"timeout"` / `"timed out"` / [`StorageError::Timeout`], which left a
/// dead local socket and the conductor's own `deadline has elapsed` classified
/// like decode errors: no retry, and — because
/// [`timeout_should_route_to_adopt`] takes this bit as its first argument — no
/// adopt-rescue either, so such a row was silently re-dropped every sweep.
///
/// This is the bit that feeds `timeout_should_route_to_adopt`: an answered
/// timeout, a `deadline has elapsed`, and a closed/refused socket ALL route to
/// the adopt arm when a peer advertises a declaration. A closed socket is not
/// identical to a timeout — it means "reconnect now might help" where a timeout
/// means "the conductor is busy, wait" — but both leave a verified peer path as
/// the only way forward, which is precisely what adoption is.
pub(crate) fn is_transient_conductor_error(err: &crate::error::StorageError) -> bool {
    !matches!(classify_conductor_error(err), ConductorErrorClass::Other)
}

/// True when the conductor never had a chance to answer — our own synthetic
/// per-attempt timeout, or a dead/refused local socket. This is the streak
/// [`HealCircuit`] counts.
fn is_never_answered(err: &crate::error::StorageError) -> bool {
    matches!(
        classify_conductor_error(err),
        ConductorErrorClass::NeverAnswered
    )
}

/// True for the SYNTHETIC per-attempt timeout this module manufactures when
/// `tokio::time::timeout` elapses on a heal call — as opposed to a timeout the
/// conductor itself ANSWERED with.
///
/// The distinction is load-bearing (2026-07-29). `HcClient::call_zome` has no
/// cancellation: when our `tokio::time::timeout` fires we stop AWAITING the call,
/// but the conductor keeps executing it. Retrying therefore does not re-try
/// anything — it stacks a SECOND (then third) concurrent zome call on a conductor
/// that is already not answering, each of which fans out its own network
/// `get_links` requests. On adam that turned one stalled row into 3× the
/// conductor load for zero forward progress.
fn is_synthetic_attempt_timeout(err: &crate::error::StorageError) -> bool {
    matches!(
        err,
        crate::error::StorageError::Timeout(m) if m.contains(HEAL_SYNTHETIC_TIMEOUT_MARKER)
    )
}

/// Whether a failed heal attempt is worth ANOTHER attempt within the leg.
///
/// Transient AND answered — i.e. the conductor came back to us, so a retry
/// genuinely re-tries. That means [`ConductorErrorClass::AnsweredTimeout`],
/// [`ConductorErrorClass::DeadlineElapsed`] (the conductor answered, with a busy
/// signal) and [`ConductorErrorClass::AdmissionShed`] (unchanged: a shed is
/// backpressure and the next attempt may find a permit).
///
/// [`ConductorErrorClass::NeverAnswered`] is excluded, and deliberately so for
/// BOTH its shapes. For our own synthetic per-attempt timeout the reason is
/// unchanged since 2026-07-29 — abandoning does not cancel the in-flight call, so
/// a retry only stacks load on an unresponsive conductor. For a dead/refused
/// socket it is a transient-equivalent class but NOT an equivalent of a timeout:
/// a closed socket earns the adopt route and the circuit streak, not an
/// immediate in-leg re-dial that would spend a 2–5s backoff proving the socket
/// is still gone (the circuit now sheds the leg instead, which is the pacing
/// this row actually needed). Such a row stays a
/// `mark_failed` gap and is re-discovered next sweep, exactly as an exhausted
/// row always has been.
fn should_retry_attempt(err: &crate::error::StorageError) -> bool {
    is_transient_conductor_error(err) && !is_never_answered(err)
}

/// Per-leg circuit breaker over CONSECUTIVE NEVER-ANSWERED calls.
///
/// Purpose: stop feeding an unresponsive conductor. Once `threshold` heal calls in
/// a row have failed without the conductor answering, the remainder of the leg
/// is shed — un-attempted rows are re-discovered next sweep (the tracker is
/// per-sweep), so nothing is lost, and the conductor gets a quiet window in which
/// its own gossip/fetch queue can drain. On the alpha fleet that queue draining is
/// precisely what lets a cell's storage arc converge to FULL, after which these
/// calls resolve locally instead of leaving the box at all.
///
/// The circuit is created fresh per leg invocation, so "open" means "yield THIS
/// leg", never a durable trip. Any ANSWERED call (success, or a failure the
/// conductor returned — including `deadline has elapsed`, which IS an answer)
/// breaks the streak — the signal is unresponsiveness, not row-level failure.
///
/// COUNTS TWO SHAPES, not one (2026-08-15). It began counting only our synthetic
/// per-attempt timeout, so susan's dead local socket — twelve
/// `Websocket closed: No connection` failures inside 3ms — landed in the
/// "conductor ANSWERED" arm and RESET the streak. The 120s leg budget was
/// unreachable at 3ms/row and the streak never advanced, so susan walked its
/// entire pending set (tens of thousands of ids) every sweep with zero yield:
/// exactly the unpaced feeding of an unresponsive conductor this circuit exists
/// to prevent, just wearing a different error text than the one it was tuned
/// against. The shared property is [`ConductorErrorClass::NeverAnswered`] — "the
/// conductor never had a chance to answer" — which is the streak's real subject.
///
/// An ADMISSION SHED is deliberately NOT in the streak: it never reached the
/// conductor either, but it is LOCAL capacity pressure, and letting it open the
/// circuit would shed a leg a perfectly responsive conductor was serving.
#[derive(Debug)]
pub(crate) struct HealCircuit {
    threshold: u32,
    consecutive_timeouts: u32,
    open: bool,
}

impl HealCircuit {
    pub(crate) fn new(threshold: u32) -> Self {
        Self {
            threshold,
            consecutive_timeouts: 0,
            open: false,
        }
    }

    /// Fold one attempt outcome into the circuit.
    pub(crate) fn record<T>(&mut self, outcome: &Result<T, crate::error::StorageError>) {
        match outcome {
            // A success closes the circuit outright.
            Ok(_) => {
                self.consecutive_timeouts = 0;
                self.open = false;
            }
            // NEVER ANSWERED — our synthetic per-attempt timeout (the conductor
            // is hung) or a dead/refused local socket (the call never left the
            // box). Both mean the conductor had no chance to answer.
            Err(e) if is_never_answered(e) => {
                self.consecutive_timeouts = self.consecutive_timeouts.saturating_add(1);
                if self.threshold > 0 && self.consecutive_timeouts >= self.threshold {
                    self.open = true;
                }
            }
            // The conductor ANSWERED (even if with an error, including a busy
            // `deadline has elapsed`): it is responsive, so the unresponsiveness
            // streak breaks. An admission shed lands here too — local pressure is
            // not evidence about the conductor.
            Err(_) => {
                self.consecutive_timeouts = 0;
            }
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn consecutive_timeouts(&self) -> u32 {
        self.consecutive_timeouts
    }
}

/// Classify a ghost-witness re-author failure into the Prometheus `class`
/// label the saga-06-heads-converge stations count
/// (`elohim_content_witness_reauthor_failed_total`) — `None` for a failure
/// that fits neither counted class (still bumps the sweep's local `failed`
/// tally and the WARN line, just not a labeled series).
///
/// The already-exists check DELEGATES to
/// `reanchor_backfill::is_already_anchored_error` rather than re-deriving a
/// second substring match — this ghost-witness sweep and the boot-time
/// re-anchor sweep hit the exact same conductor error text
/// (`create_content`'s duplicate-id Guest error) and must never classify it
/// differently. The chain-head-moved check is a substring match on the same
/// verbatim conductor text the WARN line already logs ("Source chain error:
/// source chain head has moved …", HDK's `SourceChainError::HeadMoved`
/// surfaced through `HcClient::call_zome`) — a chronically busy own-chain
/// writer racing this node's own re-author call (station A).
fn classify_reauthor_failure_class(err: &crate::error::StorageError) -> Option<&'static str> {
    if crate::services::reanchor_backfill::is_already_anchored_error(err) {
        Some("already_exists")
    } else if err.to_string().contains("source chain head has moved") {
        Some("chain_head_moved")
    } else {
        None
    }
}

/// The classified result of healing ONE row, for the `/metrics` outcome counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HealOutcomeKind {
    /// Conductor answered and the projection write succeeded on the first attempt.
    Healed,
    /// Conductor answered and the write succeeded, but only after ≥1 transient
    /// retry — the signal that the bounded retry is doing real work on a saturated
    /// conductor (vs `timeout_exhausted`, where it could not recover the row).
    TimeoutRetried,
    /// Every attempt hit a transient (timeout-class) error — row stays a gap,
    /// re-discovered next sweep.
    TimeoutExhausted,
    /// Conductor definitively could not see the row (`Ok(None)`) — retried next
    /// sweep, never immediately.
    Missing,
    /// The own conductor answered `Ok(None)` for a DIVERGENT id on the LAST
    /// attempt its cross-sweep [`MissLedger`] budget allows. The conductor cannot
    /// see the commitment this projection holds, so no number of further reads
    /// from it will converge the row: the gap is ADJUDICATED (counted into
    /// `divergent_refused`) rather than left actionable forever.
    ///
    /// Honest because the gap does not vanish — it stays in the divergence TOTAL
    /// and on `elohim_projection_reconcile_known_divergent` — it merely stops
    /// being claimed as something THIS peer can act on. Only the peer whose
    /// conductor holds the entry can move it.
    ///
    /// Deliberately NARROW: it fires only for ids this sweep classified
    /// divergent, so `divergent_refused` can never exceed the divergence it is
    /// subtracted from. A plain ABSENT-LOCAL miss keeps [`Self::Missing`] and
    /// stays on the `failed` term, which the ledger already bounds by ceasing to
    /// admit it. And it never covers a TIMEOUT: an unreachable conductor is LOAD,
    /// and the quiesce gate must keep seeing it.
    MissingRefused,
    /// The leg REPLAYED a cached [`Self::Missing`] answer for this id rather
    /// than re-asking the conductor for it (`services::heal_backoff`, drain
    /// lever 2). Downstream effect is identical to `Missing` in every respect —
    /// same ghost candidate, same adopt routing, same `mark_failed` — so this is
    /// counted apart ONLY so the `missing` series keeps meaning "the conductor
    /// answered nothing", and so the reclaimed round-trips are countable.
    ///
    /// `missing_deferred` RISING while `missing` FALLS is the lever working. If
    /// `missing` stays flat while this climbs, the ledger is not being consulted;
    /// if `healed` falls as this rises, the window is too long.
    MissingDeferred,
    /// A non-transient error (decode/logic) or a projection-write failure — retried
    /// next sweep, but no in-leg retry (no free window fixes it).
    Failed,
    /// Content arm, `StampMode::GapFill`: the conductor gave a FALLBACK (non-
    /// canonical) answer and the row already carries a DIFFERENT declared head, so
    /// heal left it to the canonical channels ([`StampOutcome::SkippedDeclared`]).
    /// Not an error and not progress — the heal is REFUSING CORRECTLY.
    RefusedDeclared,
    /// Content arm, `StampMode::HealCanonical`: the conductor's CANONICAL answer is
    /// not provably newer than the adopted head, so the heal kept the adopted head
    /// ([`StampOutcome::SkippedStale`]). Also a correct refusal.
    RefusedStale,
    /// The local row vanished between the presence check and the stamp
    /// ([`StampOutcome::NoRow`]) — resolved, not a conductor miss.
    NoRow,
    /// The stamp wrote, but the declared HEAD did not move: the row already held
    /// the action the own conductor answered with
    /// ([`StampOutcome::Refreshed`]). Real work (patch refresh + ordering
    /// backfill) but NOT convergence — the peer-advertised anchor this row was
    /// enqueued for is still divergent, and will be re-enqueued next sweep.
    ///
    /// A sustained high `refreshed` rate against a non-zero `divergent_anchor` is
    /// the SPIN signature: the two peers hold genuinely different roots, the own
    /// conductor keeps answering with its own, and no amount of healing can
    /// converge them — only a canonical channel can. That diagnosis was
    /// previously indistinguishable from real healing.
    Refreshed,
    /// Content arm: a NON-canonical (fallback / root-author-election) answer would
    /// have `GapFill`-ed an UNDECLARED row with THIS node's own root, while a peer
    /// advertises a real declaration for the id. The stamp was SKIPPED and the id
    /// handed to the adopt-before-author arm instead.
    ///
    /// This is the third site of the self-election defect, and the most insidious:
    /// unlike the re-anchor and ghost sweeps (which the pre-flight guards), a
    /// GapFill self-election is TERMINAL. Once the row carries this node's own
    /// root as its declaration it is anchored (so the re-anchor sweep skips it)
    /// and conductor-resolvable (so the ghost sweep skips it), and the decision
    /// rule then answers `Hold` forever. The divergence goes quiet, permanently,
    /// with `elohim_content_head_adopted_total` flat — invisible.
    DeferredToAdopt,
    /// Content arm: a BATCH conductor call failed at the CALL level (the
    /// conductor answered nothing for the whole chunk — websocket error,
    /// decode failure, or similar infrastructure fault). Every id in the
    /// failed chunk returns to `pending` with backoff; NOT `mark_failed` (that
    /// would burn `MAX_RETRIES` against a conductor that never spoke about
    /// these ids at all). Before this outcome existed, a whole-leg `break`
    /// made this path invisible — it wrote only the head-batch-extern series,
    /// never the per-row heal-outcome one B1 makes legible.
    CallFailed,
    /// The batch resolver never started this id (`HeadBatchResolution::unattempted`
    /// — a per-chunk budget/ceiling stop, e.g. `BatchStopReason::BudgetExhausted`).
    /// NEVER a failure and NEVER `mark_failed`: the coordinator declined to even
    /// look at the id, so spending a retry budget on it would poison the
    /// [`MissLedger`] for a condition that is purely about the coordinator's
    /// clock. Left in `pending`, re-attempted next sweep.
    Unattempted,
    /// REA arm: the own conductor answered from BEHIND the local row's standing
    /// in [`crate::db::models::commitment_lifecycle_order`], so the heal REFUSED
    /// to write it ([`ReaHealWrite::RefusedConductorBehind`]). Not an error and
    /// not progress — a correct refusal, sibling to `refused_declared` /
    /// `refused_stale` on the content arm.
    ///
    /// This series RISING means the substrate is disagreeing with itself about a
    /// commitment's standing: a notarized state move has landed in the
    /// projection but the conductor this node reads back from has not caught up
    /// (or is resolving a superseded action). A sustained non-zero is worth a
    /// look at the WRITE path, not just the heal path — before this outcome
    /// existed the same condition was counted as `healed` while it walked a
    /// cancelled hosting contract back to `active`.
    ConductorBehind,
    /// REA arm: the leg REPLAYED an already-ADJUDICATED refusal for this id
    /// (`Refreshed` or `ConductorBehind`) rather than re-reading the own
    /// conductor for it, because the evidence that produced that verdict is
    /// unchanged (`services::rea_verdict_backoff`).
    ///
    /// Downstream effect is identical to the arm it replays in EVERY respect —
    /// same `mark_completed`, same `divergent_refused` contribution, same
    /// `caughtUp`/`converged`/`/p2p/status` reading — so this is counted apart
    /// ONLY so the `refreshed` and `conductor_behind` series keep meaning "the
    /// conductor answered", and so the reclaimed round-trips are countable. The
    /// per-verdict split lives on
    /// `elohim_rea_heal_refused_skipped_total{verdict}`.
    ///
    /// `refused_deferred` RISING while `refreshed` FALLS is the lever working.
    /// If `refreshed` stays flat while this climbs, the ledger is not being
    /// consulted; if `healed` falls as this rises, the window is too long.
    RefusedDeferred,
}

impl HealOutcomeKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            HealOutcomeKind::Healed => "healed",
            HealOutcomeKind::TimeoutRetried => "timeout_retried",
            HealOutcomeKind::TimeoutExhausted => "timeout_exhausted",
            HealOutcomeKind::Missing => "missing",
            HealOutcomeKind::MissingRefused => "missing_refused",
            HealOutcomeKind::MissingDeferred => "missing_deferred",
            HealOutcomeKind::Failed => "failed",
            HealOutcomeKind::RefusedDeclared => "refused_declared",
            HealOutcomeKind::RefusedStale => "refused_stale",
            HealOutcomeKind::NoRow => "no_row",
            HealOutcomeKind::Refreshed => "refreshed",
            HealOutcomeKind::DeferredToAdopt => "deferred_to_adopt",
            HealOutcomeKind::CallFailed => "call_failed",
            HealOutcomeKind::Unattempted => "unattempted",
            HealOutcomeKind::ConductorBehind => "conductor_behind",
            HealOutcomeKind::RefusedDeferred => "refused_deferred",
        }
    }
}

/// Would a `GapFill` stamp of a NON-canonical own-conductor answer amount to
/// SELF-ELECTION over a peer's real declaration?
///
/// Pure + total so the exact live trace is testable without a conductor:
/// cross-root id lands NULL-anchored on peer B at boot → the re-anchor sweep
/// authors a non-declaring root (correct, guarded) → P2P comes up → discovery
/// classifies the id Divergent against peer A's anchor → `heal_content` runs
/// FIRST in `run_heal`, ahead of both pre-flight-guarded sweeps → B's conductor
/// cannot resolve A's canonical link across the gossip gap, so it answers
/// `canonical == false` with B's OWN fallback root → `GapFill` fills the
/// undeclared row with it.
///
/// That write is terminal. The row is now anchored (invisible to the re-anchor
/// sweep) and conductor-resolvable (invisible to the ghost sweep), so it never
/// reaches [`crate::services::head_adoption::try_adopt_canonical_head`] again,
/// and if it did the rule would answer `Hold`. A's declaration is ignored
/// forever and nothing counts it.
///
/// Three conditions, all required:
/// - **`!answer_canonical`** — a canonical answer carries real authority and
///   keeps `HealCanonical` semantics untouched.
/// - **`peer_advertises_declaration`** — with no peer hint there is no better
///   claim to defer to, so `GapFill` remains the right, unchanged behaviour.
/// - **`local_declared.is_none()`** — only an UNDECLARED row is at risk;
///   `GapFill` on a declared row already refuses (`SkippedDeclared`).
///
/// This does not widen `Declare` and does not change what `GapFill` writes. It
/// keys on the authority the write CARRIES — a fallback self-root is the weakest
/// authority there is, and filling with it while a peer advertises a real
/// declaration is squatting, not filling absence.
pub(crate) fn gapfill_would_self_elect(
    answer_canonical: bool,
    peer_advertises_declaration: bool,
    local_declared: Option<&str>,
) -> bool {
    !answer_canonical && peer_advertises_declaration && local_declared.is_none()
}

/// RC-4: would applying an incoming heal patch's `reach` NARROW a
/// distribution-safe local row into a scoped tier?
///
/// Pure + total so the guard is testable without a pool, mirroring
/// [`gapfill_would_self_elect`]. `local_reach: None` (no local row, or the
/// caller's lookup failed/skipped) never narrows — there is no known
/// distribution-safe row to protect, so the patch proceeds exactly as it did
/// before this guard existed.
pub(crate) fn reach_patch_would_narrow(local_reach: Option<&str>, incoming_reach: &str) -> bool {
    local_reach.is_some_and(crate::db::content_diesel::is_distribution_safe_reach)
        && !crate::db::content_diesel::is_distribution_safe_reach(incoming_reach)
}

/// Should a FAILED own-conductor resolve be handed to the adopt-before-author arm
/// instead of simply dropped for the sweep?
///
/// Pure + total so the routing rule is testable without a conductor (same reason
/// [`gapfill_would_self_elect`] is extracted).
///
/// YES exactly when the failure was TRANSIENT (our conductor's own condition, not
/// an authoritative denial of the row) AND a peer advertises a declaration for
/// the id, i.e. there is a verified peer path to try. A non-transient failure is
/// a decode/logic error that adoption cannot fix, and without a peer hint there
/// is nothing to adopt FROM.
///
/// The `transient` bit is [`is_transient_conductor_error`]-shaped wherever a
/// [`crate::error::StorageError`] is the input, so ALL THREE transient classes
/// route here: an answered timeout ("busy, wait"), a `deadline has elapsed`
/// ("busy, my own budget blew"), and a closed/refused socket ("reconnect now
/// might help"). The last is the 2026-08-15 addition — a row whose socket was
/// dead reached neither the ghost list (that needs an observed `Ok(None)`) nor
/// this route, so it was re-dropped every sweep forever. Batch call sites pass
/// the coordinator's typed backpressure bit instead, which is the same
/// distinction expressed in the batch vocabulary.
///
/// This closes the drop-forever hole: before this, a timed-out row landed in
/// NEITHER the ghost list (that needs `Ok(None)`) nor the adopt list, so an
/// unresponsive conductor meant the id was silently re-dropped every sweep.
pub(crate) fn timeout_should_route_to_adopt(
    transient: bool,
    peer_advertises_declaration: bool,
) -> bool {
    transient && peer_advertises_declaration
}

/// Should a DECLARED row whose divergence heal just REFUSED be handed to the
/// adopt/contest arm?
///
/// Pure + total, a sibling of [`gapfill_would_self_elect`] — same reason: this is
/// candidate ADMISSION, and admission rules belong where they can be read and
/// tested without a conductor.
///
/// ## The dead-end this opens (live evidence, edge #1291)
///
/// A CHAIN-HOLDING pod resolves its declared rows successfully, so they never
/// touch the conductor-missing or timeout routes. And [`gapfill_would_self_elect`]
/// requires `local_declared.is_none()`, so a DECLARED row fails that guard by
/// construction too. Such a row therefore lands in the general heal arm, gets
/// `StampOutcome::SkippedDeclared` ("row already declared — heal left it to the
/// canonical channels", the ~3.5k/hr class), is marked completed, and is pushed
/// to NO candidate list. It never reaches `decide_head_action` at all.
///
/// The consequence is that the DHT election never receives a candidate from
/// either side: the conductor-missing side cannot declare (no local chain — 887
/// `contest_failed{no_local_chain}` in the first window), and the chain-holding
/// side — which CAN declare — never enters the decision rule. `fetch_none = 0`
/// was the tell: no holding pod ever got as far as fetching.
///
/// Admitting the row changes NO decision logic. It flows into the existing rule
/// as `(conductor_canonical=false, peer_declared=true, local_declared=true,
/// election=false)` → `ContestPeer`, which is exactly the branch already built
/// and tested for it.
///
/// Four conditions, all required:
/// - **`!answer_canonical`** — a canonical answer is already handled by
///   `HealCanonical` semantics; nothing to contest.
/// - **`local_declared`** — an undeclared row keeps its existing routes
///   (`gapfill_would_self_elect` owns that case).
/// - **`peer_advertises_different_head`** — no divergence, no contest. Equality
///   here means the two sides already agree on the head.
/// - **`!local_has_canonical_election`** — QUIESCENCE. A row obeying an election
///   is settled; re-admitting it would re-contest a decided question every sweep.
pub(crate) fn declared_divergence_should_route_to_contest(
    answer_canonical: bool,
    local_declared: bool,
    peer_advertises_different_head: bool,
    local_has_canonical_election: bool,
) -> bool {
    !answer_canonical
        && local_declared
        && peer_advertises_different_head
        && !local_has_canonical_election
}

/// Should an UNDECLARED row whose divergence heal just answered `Refreshed` be
/// handed to the adopt/contest arm? — the SPIN discharge (2026-08-14), sibling
/// of [`declared_divergence_should_route_to_contest`] one authority plane down.
///
/// ## The dead-end this opens
///
/// The `Refreshed` outcome was the LAST refusal site with no candidate
/// admission: an anchor-divergent UNDECLARED row resolves fine (the own
/// conductor answers the head the row already holds), stamps as a no-op, and is
/// pushed to NO candidate list — while `ContestPeer` requires `local_declared`
/// and ghost-decay requires an observed-ABSENT conductor. The DHT election
/// therefore received a candidate from NEITHER side of an undeclared two-way
/// root conflict, and the ids cycled through the [`MissLedger`] forever
/// (`known_divergent{stream="content"}` = 13/13/13 on the household mesh,
/// zero `Healed` outcomes, membership rotating through admit→exhaust→readmit).
///
/// Admitting the row changes NO decision logic: it flows into
/// [`crate::services::head_adoption::decide_head_action`] as
/// `(conductor_canonical=false, peer_declared=false, local_declared=false,
/// election=false, divergent=true)` → `ContestDivergent` — symmetric
/// self-candidacy, the one supply act available to this class (the head-record
/// responder's hint-inflation guard makes peer-head candidacy structurally
/// impossible for an undeclared advertiser, by design).
///
/// Four conditions, all required:
/// - **`!answer_canonical`** — a canonical answer means an election already
///   exists; the ordinary heal obeys it.
/// - **`!local_declared`** — the declared half is
///   [`declared_divergence_should_route_to_contest`]'s case.
/// - **`peer_advertises_divergent_anchor`** — the live evidence: a peer
///   advertised a different non-empty anchor for this id THIS sweep and the id
///   was ADMITTED as actionable divergence.
/// - **`!local_has_canonical_election`** — QUIESCENCE, same as every contest
///   gate: a settled row is never re-contested.
pub(crate) fn undeclared_divergence_should_route_to_contest(
    answer_canonical: bool,
    local_declared: bool,
    peer_advertises_divergent_anchor: bool,
    local_has_canonical_election: bool,
) -> bool {
    !answer_canonical
        && !local_declared
        && peer_advertises_divergent_anchor
        && !local_has_canonical_election
}

/// Should a CONDUCTOR-MISSING row (`resolve_content_head` answered `Ok(None)`)
/// also be routed to the adopt-before-author arm?
///
/// YES whenever a peer advertises a declaration for it. `Ok(None)` means this
/// node's own conductor holds no chain for an id its projection DOES carry — so
/// there is nothing local to adopt and, if anyone is to be believed about this
/// head, it is the peer.
///
/// ## The hole this closes (the MISSING class, 2026-08-01)
///
/// `Ok(None)` is the LARGEST heal outcome class on a live peer, and until now it
/// reached adoption only INDIRECTLY, via [`witness_ghost_anchors`] — which first
/// narrows its candidates with `anchored_content_reaches_for_ids`, i.e. to rows
/// that already CLAIM an anchor. A conductor-missing row whose
/// `dht_anchor_hash` is NULL — precisely the `ContentGap::AnchorGap` class that
/// dominates the content gap set — was filtered straight back out and never saw
/// the pre-flight at all. It fell instead to [`witness_bootstrap`], which
/// AUTHORS a fresh root: the exact self-election adopt-before-author exists to
/// prevent, performed on the one class most likely to have a peer already
/// holding the crown.
///
/// Routing here is precedence-correct because `run_heal` drains
/// `adopt_deferred_heads` FIRST, before either witness sweep — so an id that
/// adopts is already declared by the time the authoring paths look at it, and
/// `try_adopt_canonical_head` returns `Hold` for an already-declared row, so
/// double-listing an id across the ghost and adopt lists is idempotent, never a
/// second declare.
///
/// The row still stays `mark_failed` (honest: WE did not heal it), exactly as
/// the timeout route does.
pub(crate) fn conductor_missing_should_route_to_adopt(peer_advertises_declaration: bool) -> bool {
    peer_advertises_declaration
}

/// Outcome of the bounded-retry conductor call for one row: the final result plus
/// whether any transient retry was taken (so a success-after-retry is countable).
pub(crate) struct RetryResult<T> {
    pub(crate) result: Result<T, crate::error::StorageError>,
    pub(crate) retried: bool,
}

/// Call the conductor for one row with a per-attempt timeout and bounded transient
/// retry. Non-transient errors and successes return immediately; a transient
/// (timeout-class) error or a per-attempt timeout backs off (jittered) and retries
/// up to `pacing.max_row_retries`. Generic over the call closure so it is unit-
/// testable with a fake op (no conductor).
pub(crate) async fn call_with_retry<T, F, Fut>(pacing: &HealPacing, mut op: F) -> RetryResult<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, crate::error::StorageError>>,
{
    let mut retried = false;
    let mut attempt: u32 = 0;
    loop {
        // WITNESS THE DISPATCH. A timeout means two different things and the
        // ledger records them differently. If the call reached the conductor, it
        // is uncancellable and MAY STILL COMMIT — that is what
        // `HEAL_SYNTHETIC_TIMEOUT_MARKER` asserts downstream. If it timed out
        // while still PARKED on the chain write gate's per-cell lock, nothing was
        // ever offered and nothing can have committed — a shed shape, not a
        // maybe-committed one. Reporting the second as the first writes a phantom
        // write into the heal ledger.
        //
        // `parked_without_dispatch`, not `!dispatched`: an `op` that never
        // reaches the gate at all (a non-zome operation, a test fake) keeps the
        // conservative maybe-committed reading, because nothing observed it.
        let witness = crate::chain_write_gate::DispatchWitness::new();
        let outcome = match tokio::time::timeout(
            pacing.attempt_timeout,
            crate::chain_write_gate::witnessed(&witness, op()),
        )
        .await
        {
            Ok(r) => r,
            Err(_elapsed) if witness.parked_without_dispatch() => {
                Err(crate::error::StorageError::Timeout(format!(
                    "{}: chain write still queued after {:?} — never dispatched",
                    crate::conductor_admission::ADMISSION_SHED_MARKER,
                    pacing.attempt_timeout
                )))
            }
            Err(_elapsed) => Err(crate::error::StorageError::Timeout(format!(
                "{HEAL_SYNTHETIC_TIMEOUT_MARKER} {:?}",
                pacing.attempt_timeout
            ))),
        };
        match outcome {
            Ok(v) => {
                return RetryResult {
                    result: Ok(v),
                    retried,
                }
            }
            Err(e) => {
                // Only an ANSWERED timeout-class error is worth another attempt
                // within the leg; anything else — including our own synthetic
                // per-attempt timeout, which does not cancel the in-flight call —
                // returns immediately (no free window fixes it, and retrying an
                // uncancelled call only stacks load). See `should_retry_attempt`.
                if attempt < pacing.max_row_retries && should_retry_attempt(&e) {
                    attempt += 1;
                    retried = true;
                    tokio::time::sleep(pacing.backoff()).await;
                    continue;
                }
                return RetryResult {
                    result: Err(e),
                    retried,
                };
            }
        }
    }
}

/// Reconciliation progress for the REA-commitment projection stream, exposed
/// via `/p2p/status` (the same surface `replication.rs` uses). Mirrors
/// `ReplicationStatus` and adds reconcile-specific observability.
///
/// Wire format: the `projectionReconcile` property of
/// `elohim/sdk/schemas/v1/views/p2p-status-view.schema.json` (an inline object,
/// mirroring the `pull` precedent). Schema contract test: the
/// `p2p_status_view_*` cases in `tests/schema_contract.rs`.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../sdk/storage-client-ts/src/generated/")]
pub struct ProjectionReconcileStatus {
    /// Gap ids discovered but not yet healed (in flight this sweep).
    #[ts(type = "number")]
    pub pending: usize,
    /// Gap ids healed from the own conductor (this sweep).
    #[ts(type = "number")]
    pub completed: usize,
    /// Gap ids the own conductor could not see (`get` returned None) — retried
    /// next sweep until MAX_RETRIES.
    #[ts(type = "number")]
    pub failed: usize,
    /// True when this SWEEP ended: every discovered gap was healed **or**
    /// exhausted retries. Deliberately NOT renamed — `/health`, `/p2p/status`
    /// and a live a2o gate consume it. It is not a convergence signal; see
    /// [`ProjectionReconcileStatus::converged`].
    pub caught_up: bool,
    /// Peers asked for an inventory in the last completed sweep.
    #[ts(type = "number")]
    pub peers_asked: usize,
    /// Gaps in the last sweep that were present locally but with a DIFFERENT
    /// anchor than a peer advertised (anchor-divergence, not just absence).
    ///
    /// This stays the TOTAL, deliberately: the wire shape is consumed by
    /// `/p2p/status` clients and a2o gates, and adjudicated divergence must never
    /// silently vanish from it. The ADJUDICATED share (heal is forbidden to move
    /// it, or its retry budget is spent) is published separately on
    /// `elohim_projection_reconcile_divergent_refused`; only the remainder —
    /// unadjudicated divergence — defeats
    /// [`ProjectionReconcileStatus::converged`].
    #[ts(type = "number")]
    pub divergent_anchor: usize,
    /// Cumulative gaps healed across all sweeps this process lifetime.
    #[ts(type = "number")]
    pub healed_total: usize,
    /// Sweeps completed this process lifetime.
    #[ts(type = "number")]
    pub sweeps: usize,
    /// Gaps abandoned at MAX_RETRIES this sweep — healed nothing, retried no
    /// more. `enqueue_missing` refuses to re-queue them, so they leave
    /// `pending` permanently; that is why `caught_up` alone overstates.
    #[ts(type = "number")]
    pub exhausted: usize,
    /// True when this peer holds what its peers advertised. `caught_up` says
    /// only that the sweep ended — an SLO may be offered over THIS field, not
    /// that one.
    ///
    /// The predicate is [`crate::metrics::converged_blockers`] (one expression,
    /// shared with `elohim_projection_reconcile_converged` so the wire field and
    /// the metric cannot disagree): the sweep MEASURED something, nothing is
    /// pending, nothing it attempted ended failed, and no UNADJUDICATED
    /// divergence remains. Note `divergent_anchor` above stays the TOTAL — a
    /// nonzero `divergentAnchor` beside `converged: true` is correct and
    /// expected when every divergent row is adjudicated.
    pub converged: bool,
}

/// Thread-safe holder for the latest sweep's status snapshot. The `GapTracker`
/// itself is per-sweep (rebuilt each cycle); this carries only the published
/// snapshot the status surface reads, plus the cumulative counters.
#[derive(Debug, Clone, Default)]
pub struct ProjectionReconcileState {
    inner: Arc<RwLock<ProjectionReconcileStatus>>,
}

impl ProjectionReconcileState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Snapshot the latest sweep status for `/p2p/status`.
    pub async fn status(&self) -> ProjectionReconcileStatus {
        self.inner.read().await.clone()
    }

    /// Publish the result of a completed sweep, advancing cumulative counters.
    ///
    /// `divergent_anchor` is the TOTAL divergence across the folded arms;
    /// `divergent_refused` is the ADJUDICATED share of it. The difference —
    /// UNADJUDICATED divergence — is what convergence is gated on.
    ///
    /// `measured` is the honesty precondition: false when no peer was asked or
    /// any arm short-circuited on a DB/query error. An unmeasured sweep publishes
    /// its (all-zero, meaningless) counts as usual — the status surface stays a
    /// faithful record of what the sweep saw — but it may NEVER claim
    /// convergence. See [`crate::metrics::converged_blockers`] for the full
    /// predicate; this method and the metric are computed from that one
    /// expression so they cannot drift.
    async fn publish_sweep(
        &self,
        counts: crate::p2p::reconcile_rails::GapCounts,
        peers_asked: usize,
        divergent_anchor: usize,
        divergent_refused: usize,
        measured: bool,
    ) {
        let divergent_actionable = divergent_anchor.saturating_sub(divergent_refused);
        let mut s = self.inner.write().await;
        s.pending = counts.pending;
        s.completed = counts.completed;
        s.failed = counts.failed;
        s.caught_up = counts.caught_up;
        s.peers_asked = peers_asked;
        s.divergent_anchor = divergent_anchor;
        s.healed_total = s.healed_total.saturating_add(counts.completed);
        s.sweeps = s.sweeps.saturating_add(1);
        s.exhausted = counts.exhausted;
        // The gap ledger converging is necessary but not sufficient: rows held
        // locally under an anchor no peer advertises are divergence this sweep
        // did not resolve, so they defeat convergence on their own — UNLESS the
        // sweep adjudicated them.
        //
        // Adjudicated means one of two things, both of which are the substrate
        // working as designed rather than a gap:
        //   1. the local row already carries a DIFFERENT declared head, so heal
        //      is FORBIDDEN to move it (only canonical channels may — see
        //      `StampOutcome::SkippedDeclared`); or
        //   2. the id has spent its cross-sweep retry budget against unchanged
        //      evidence (`MissLedger`).
        // Gating on the TOTAL made `converged` unreachable fleet-wide for as long
        // as ONE correctly-refused row existed (matthew: 6071 refused_declared vs
        // 8 healed in 12h), which is not an honest zero — it is a metric that
        // cannot move. Gating on the remainder keeps the honest half: a row nobody
        // has adjudicated still defeats convergence.
        //
        // TWO further terms make this an honesty FLOOR rather than a best case:
        //
        //   3. `failed > 0` — a gap this sweep ATTEMPTED ended failed (the
        //      conductor answered `None`/`Err`). A sweep that could not resolve
        //      what it tried has not converged, and saying otherwise is the
        //      whole failure mode this gauge exists to catch. Steady state stays
        //      REACHABLE: an id the conductor genuinely cannot see exhausts into
        //      the `MissLedger` after `MAX_RETRIES` and stops being attempted at
        //      all, so it stops producing `failed`. The ledger's re-admit wave
        //      every `MISS_READMIT_SWEEPS` dormant sweeps honestly flaps this
        //      term for a few sweeps per cycle — that flap is the substrate
        //      re-checking a dormant claim, not noise to be smoothed away.
        //   4. `measured` — no peer asked, or an arm short-circuited on a
        //      DB/query error, means this sweep OBSERVED NOTHING. Its all-zero
        //      counts are indistinguishable from a healthy in-sync sweep, and
        //      `run_heal` publishes regardless, so without this term a database
        //      outage reads as convergence: the purest false green there is.
        //
        // `elohim_projection_reconcile_converged_blocked_by{term}` publishes
        // WHICH of the four terms is responsible, every sweep — so a stuck fleet
        // reports its own cause instead of being deduced from a code read (which
        // is how the vacuous `exhausted` term got blamed for months).
        s.converged =
            crate::metrics::converged_gauge_value(&counts, divergent_actionable, measured) == 1;
        // Same call site as the wire field on purpose: metric and /p2p/status
        // are written together, so they cannot drift apart the way /health and
        // /p2p/status did (1860 vs 148 in the same minute, 2026-07-25).
        crate::metrics::record_reconcile_sweep(&counts, divergent_actionable, measured);
    }
}

/// Discovery-side output for the REA arm: the gap set (as a per-sweep
/// [`GapTracker`]) plus the observability numbers, carried to the heal leg.
/// Discovery needs no conductor, so it runs every tick even before the lamad
/// bridge lands.
pub struct ReaDiscovery {
    tracker: GapTracker,
    discovered_by: std::collections::HashMap<String, String>,
    /// Already-held rows whose peer-advertised anchor or lifecycle changed.
    /// Scheduling evidence only: the heal leg still verifies its own conductor.
    divergent_ids: std::collections::HashSet<String>,
    peers_asked: usize,
    ids_discovered: usize,
    divergent_anchor: usize,
    /// The DISCOVERY-side adjudicated share of `divergent_anchor` — divergence
    /// this sweep is no longer able to resolve, and which therefore must not
    /// defeat convergence.
    ///
    /// REA rows carry no declaration-ordering column, so there is no
    /// "already declared" refusal on this arm (the content arm's dominant class).
    /// What this counts is the **retry-exhausted** class: a divergent id whose
    /// cross-sweep [`MissLedger`] budget is spent against unchanged peer
    /// evidence. It is held back from the tracker, so the heal leg will never
    /// see it again — counting it as unresolved divergence forever is exactly
    /// what pinned `elohim_projection_reconcile_converged` at 0.
    ///
    /// The arm's OTHER adjudicated class — the own conductor confirming the
    /// anchor the local row already holds — can only be known from a conductor
    /// answer, so it is counted heal-side ([`ReaHealOutcome::divergent_refused`])
    /// and added to this before `publish_sweep`. The two buckets PARTITION the
    /// divergence set: an exhausted id is never admitted to the tracker, so it
    /// cannot also be healed.
    divergent_refused: usize,
    /// Gap ids the cross-sweep [`MissLedger`] held back this sweep (retry budget
    /// spent against unchanged evidence). Published on
    /// `elohim_projection_reconcile_exhausted{stream="rea"}`.
    exhausted_persistent: usize,
    local_total: usize,
    /// Rows present locally with the SAME anchor a peer advertises but a
    /// DIFFERENT lifecycle `state` — this arm's SECOND divergence axis, named
    /// [`ReaRowGap::StateDivergent`].
    ///
    /// Counted separately from `divergent_anchor` (different failure, different
    /// cure) and published on
    /// `elohim_projection_reconcile_state_divergent{stream="rea"}`, but folded
    /// into the `divergent` gauge and into the gap set exactly like an anchor
    /// divergence — these rows are ACTIONABLE and heal from the own conductor.
    divergent_state: usize,
    /// Divergent ids whose cross-sweep [`MissLedger`] budget was spent by THIS
    /// sweep's admission — the last attempt the ledger will grant under the
    /// current evidence ([`MissLedger::budget_spent`]).
    ///
    /// Carried to the heal leg so that a conductor `Ok(None)` on one of these can
    /// be ADJUDICATED ([`HealOutcomeKind::MissingRefused`]) instead of marked
    /// failed for a budget that no longer exists. Discovery is the only place
    /// that can know this — the ledger is per-node and long-lived, while the
    /// tracker the heal leg sees is rebuilt every sweep.
    exhausting_divergent: std::collections::HashMap<String, u32>,
    /// gap id → the EVIDENCE this sweep enqueued it on, as
    /// `advertised_anchor|advertised_state|local_anchor|local_state`.
    ///
    /// Carried to the heal leg as the second half of the settled-verdict
    /// ledger's key ([`crate::services::rea_verdict_backoff`]): the leg
    /// remembers an ADJUDICATED refusal against the exact evidence that produced
    /// it, so any change in what peers advertise OR in the local row's own
    /// standing re-admits the id on the very next sweep. Only discovery can know
    /// this — the advertised halves come from the peer inventory responses and
    /// the local halves from the local-inventory query, both of which are
    /// already in hand here, so the key costs no extra I/O.
    heal_evidence: std::collections::HashMap<String, String>,
    /// This arm actually OBSERVED the state it reports. False when the arm
    /// short-circuited on a DB/query error (see [`ReaDiscovery::empty`]).
    ///
    /// A short-circuited arm returns all-zero counts that are indistinguishable
    /// from a healthy in-sync arm, and `run_heal` publishes the sweep anyway —
    /// so without this bit a database outage reads as CONVERGENCE. Every
    /// unmeasured arm forces `converged=false` and lights
    /// `elohim_projection_reconcile_converged_blocked_by{term="unmeasured"}`.
    measured: bool,
    /// This sweep's [`MissLedger`] facts for the REA stream, filled in by
    /// [`run_discovery`] once every arm has run and carried to the heal leg's
    /// roll-up line.
    ///
    /// Only `run_discovery` can know this — the ledger is owned there (one
    /// owner, no lock) and the heal leg never sees it. Before this, the dormant
    /// arm was invisible above `debug`: a node paying nothing for a set it had
    /// given up on and a node quietly re-asking it every 30 seconds logged
    /// identically.
    miss_facts: MissLedgerFacts,
}

impl ReaDiscovery {
    /// Empty discovery (db unavailable this tick) — the heal leg has nothing to do.
    /// UNMEASURED by construction: nothing was observed, so nothing may be claimed.
    fn empty() -> Self {
        Self {
            tracker: GapTracker::new(MAX_RETRIES),
            discovered_by: std::collections::HashMap::new(),
            divergent_ids: std::collections::HashSet::new(),
            peers_asked: 0,
            ids_discovered: 0,
            divergent_anchor: 0,
            divergent_state: 0,
            exhausting_divergent: std::collections::HashMap::new(),
            heal_evidence: std::collections::HashMap::new(),
            divergent_refused: 0,
            exhausted_persistent: 0,
            local_total: 0,
            measured: false,
            miss_facts: MissLedgerFacts::default(),
        }
    }
}

/// The discovery-side plan both reconcile arms produce, consumed by the heal leg.
pub struct SweepPlan {
    rea: ReaDiscovery,
    content: ContentDiscovery,
    collectives: CollectivesDiscovery,
    participations: crate::p2p::participations_reconcile::ParticipationsDiscovery,
    humans: crate::p2p::humans_reconcile::HumansDiscovery,
    /// Where the heal leg reports which owed re-admission reads it EXECUTED —
    /// see [`ReadReceipts`]. A plan that is dropped reports nothing, so its
    /// owed reads stay owed.
    receipts: ReadReceipts,
}

/// What the per-tick heal scheduler should do, given whether the lamad bridge is
/// up and whether a heal leg is already running. Keeps the single-flight decision
/// pure and unit-testable, off the `main.rs` boot loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealAction {
    /// Bridge up and no heal in flight — spawn the heal leg for this tick's plan.
    Spawn,
    /// A heal leg from an earlier tick is still running — skip (never two
    /// concurrent heal legs). Discovery already ran this tick.
    SkipInFlight,
    /// The lamad bridge has not connected yet — the conductor-dependent heal is
    /// deferred. Discovery already ran this tick.
    SkipNoBridge,
}

/// Fold the per-arm post-heal [`GapCounts`] into ONE sweep-level count.
///
/// ## Why this exists (F-D, 2026-08-01)
///
/// `publish_sweep` used to receive the **REA arm's** counts alone, so the
/// operator-facing `converged` — and `elohim_projection_reconcile_converged` —
/// could not see the content arm AT ALL except through the divergence term. A
/// content backlog of thousands of un-healed gaps was structurally invisible to
/// the one gauge an SLO is offered over. Folding is therefore strictly STRICTER
/// than the previous behaviour: nothing that blocked convergence before stops
/// blocking it now, and a whole arm that was invisible now counts.
///
/// ## What "converged" means after the fold
///
/// **No ACTIONABLE work is outstanding on any arm.** Numeric fields sum;
/// `caught_up` and `converged` are ANDed — a sweep is only over, and a peer only
/// converged, when EVERY arm says so. `caught_up` is folded rather than left
/// REA-only on purpose: publishing a summed `pending` beside an un-folded
/// `caught_up` would let the two disagree on the same surface, which is exactly
/// the metric/status drift `publish_sweep` writes both fields together to avoid.
///
/// ## What is deliberately SET ASIDE (and why that is not a relaxation)
///
/// - **Refused-adjudicated divergence** — the row already carries a different
///   declared head (heal is forbidden to move it), or its cross-sweep budget is
///   spent. Handled by `publish_sweep`'s `divergent_actionable` subtraction, not
///   here; it stays visible on `..._divergent` / `..._divergent_refused`.
/// - **Cross-sweep [`MissLedger`] exhaustion** — already set aside BY
///   CONSTRUCTION: an `Admission::Exhausted` id is never admitted to a
///   `GapTracker`, so it cannot appear in any arm's `pending` or `exhausted`.
///   It stays visible on `..._exhausted`.
///
/// Note this is NOT the same number as [`GapCounts::exhausted`], which counts
/// rows THIS sweep attempted up to `max_retries` and abandoned — genuinely
/// undone work, and blocking, exactly as it already was for REA. Set-aside is a
/// property of the ledger, not a licence to stop counting failed attempts.
fn fold_arm_counts(
    arms: &[crate::p2p::reconcile_rails::GapCounts],
) -> crate::p2p::reconcile_rails::GapCounts {
    let mut folded = crate::p2p::reconcile_rails::GapCounts {
        caught_up: true,
        converged: true,
        ..Default::default()
    };
    for arm in arms {
        folded.pending = folded.pending.saturating_add(arm.pending);
        folded.completed = folded.completed.saturating_add(arm.completed);
        folded.failed = folded.failed.saturating_add(arm.failed);
        folded.exhausted = folded.exhausted.saturating_add(arm.exhausted);
        folded.caught_up &= arm.caught_up;
        folded.converged &= arm.converged;
    }
    folded
}

/// Decide the per-tick heal action. Bridge-absence takes precedence over the
/// single-flight guard: with no conductor there is nothing to spawn regardless.
pub fn heal_decision(bridge_up: bool, heal_in_flight: bool) -> HealAction {
    if !bridge_up {
        HealAction::SkipNoBridge
    } else if heal_in_flight {
        HealAction::SkipInFlight
    } else {
        HealAction::Spawn
    }
}

/// Ceiling on the peer-reported inventory total the rotating window trusts.
///
/// A buggy or adversarial peer that reports a huge `total` would otherwise pin the
/// window offset ever upward: `requested + page` (bounded by `u32`) can never
/// reach a `u64::MAX`-ish claim, so the wrap-to-0 test never fires — the offset
/// climbs to the `u32::MAX` saturation plateau and every peer is queried past its
/// real corpus forever, silently recreating the whole-table invisibility this
/// cursor exists to close. Clamping `max_total` to this ceiling bounds window
/// progress independent of any single peer's claim, and the wrap still fires at
/// the clamp. Mirrors [`crate::p2p::sync_protocol::MAX_SYNC_LIST_OFFSET`], which
/// bounds a lying always-`has_more` peer on the ListDocuments chain. A genuine
/// corpus larger than this windows its first N rows per rotation (raise
/// deliberately if a real projection ever approaches it).
pub(crate) const MAX_INVENTORY_WINDOW_TOTAL: u64 = 100_000;

/// Rotating per-table window cursor for the `ProjectionInventory` reconcile.
///
/// The responder caps each inventory at [`PROJECTION_INVENTORY_CAP`] rows ordered
/// hot-set-first; a corpus larger than the cap needs successive sweeps to advance
/// a window across the whole table, or its cold tail past the cap stays
/// permanently invisible to this arm (the structural non-convergence the honest
/// `total` exposes and this cursor closes). Lives for the discovery task's
/// lifetime (one per process, owned by the single discovery loop — no locking).
/// Advances by one page each sweep and wraps at the largest peer-reported total
/// (clamped by [`MAX_INVENTORY_WINDOW_TOTAL`]), so a modest corpus that fits one
/// page never leaves offset 0 and no single peer's claim can strand the window.
#[derive(Debug, Default)]
pub struct InventoryWindow {
    /// table → next offset to request on the coming sweep.
    offsets: std::collections::HashMap<String, u32>,
}

impl InventoryWindow {
    pub fn new() -> Self {
        Self::default()
    }

    /// The offset to request for `table` this sweep (0 until advanced).
    pub(crate) fn offset_for(&self, table: &str) -> u32 {
        self.offsets.get(table).copied().unwrap_or(0)
    }

    /// Advance the window for `table` after a sweep that requested `requested` and
    /// saw `max_total` as the largest peer-reported corpus size. Advances by one
    /// page ([`PROJECTION_INVENTORY_CAP`]); wraps to 0 once the window has covered
    /// the whole corpus (or no peer reported a corpus larger than one page — the
    /// common small-corpus case, which then stays pinned at offset 0).
    ///
    /// `max_total` is clamped to [`MAX_INVENTORY_WINDOW_TOTAL`] BEFORE the wrap
    /// test, so a single peer's inflated `total` can never push the offset onto
    /// the `u32` saturation plateau where it would never wrap (see the const).
    pub(crate) fn advance(&mut self, table: &str, requested: u32, max_total: u64) {
        let page = u32::try_from(PROJECTION_INVENTORY_CAP).unwrap_or(u32::MAX);
        let bounded_total = max_total.min(MAX_INVENTORY_WINDOW_TOTAL);
        let next = requested.saturating_add(page);
        let wrapped = if u64::from(next) >= bounded_total {
            0
        } else {
            next
        };
        self.offsets.insert(table.to_string(), wrapped);
    }
}

#[cfg(test)]
mod inventory_window_tests {
    use super::*;

    /// The documented page size the conversion path must yield (Fix 2b review).
    #[test]
    fn page_size_conversion_matches_cap() {
        let page = u32::try_from(PROJECTION_INVENTORY_CAP).unwrap_or(u32::MAX);
        assert_eq!(
            page, 2000,
            "the CAP→u32 conversion yields the documented page"
        );
        let mut w = InventoryWindow::new();
        // A corpus of many pages advances by exactly one page.
        w.advance("content", 0, u64::from(page) * 10);
        assert_eq!(w.offset_for("content"), page);
    }

    #[test]
    fn new_window_starts_at_zero() {
        let w = InventoryWindow::new();
        assert_eq!(w.offset_for("content"), 0);
        assert_eq!(w.offset_for("rea_commitments"), 0);
    }

    #[test]
    fn advances_by_page_then_wraps_at_corpus_end() {
        let mut w = InventoryWindow::new();
        let page = u32::try_from(PROJECTION_INVENTORY_CAP).unwrap();
        let total = u64::from(page) * 2 + 5; // just over two pages
        w.advance("content", 0, total);
        assert_eq!(w.offset_for("content"), page, "0 -> one page");
        w.advance("content", page, total);
        assert_eq!(w.offset_for("content"), page * 2, "page -> two pages");
        // next (3*page) >= total -> wrap to 0 (whole corpus covered).
        w.advance("content", page * 2, total);
        assert_eq!(w.offset_for("content"), 0, "past corpus end -> wrap");
    }

    #[test]
    fn small_corpus_stays_pinned_at_zero() {
        let mut w = InventoryWindow::new();
        // Fits one page: next(=page) >= total -> stays at 0 forever.
        w.advance("content", 0, 10);
        assert_eq!(w.offset_for("content"), 0);
    }

    #[test]
    fn zero_total_peer_never_advances() {
        let mut w = InventoryWindow::new();
        // No peer answered (max_total 0): bounded_total 0, next >= 0 -> wrap to 0.
        w.advance("content", 0, 0);
        assert_eq!(w.offset_for("content"), 0);
        // Even from a non-zero offset, a zero-total sweep resets to 0.
        w.advance("content", 4000, 0);
        assert_eq!(w.offset_for("content"), 0);
    }

    #[test]
    fn adversarial_huge_total_is_clamped_so_window_still_wraps() {
        let mut w = InventoryWindow::new();
        let page = u32::try_from(PROJECTION_INVENTORY_CAP).unwrap();
        let clamp = u32::try_from(MAX_INVENTORY_WINDOW_TOTAL).unwrap();
        // Two pages below the ceiling with a u64::MAX claim: still advances (the
        // clamp does not wrap us early inside the trusted window).
        let below = clamp - page - page;
        w.advance("content", below, u64::MAX);
        assert_eq!(
            w.offset_for("content"),
            below + page,
            "a clamped huge total still advances below the ceiling"
        );
        // At the ceiling boundary the clamp forces the wrap a lying peer's raw
        // total would otherwise prevent (the u32-plateau bug this const fixes).
        w.advance("content", clamp - page, u64::MAX);
        assert_eq!(
            w.offset_for("content"),
            0,
            "clamp forces wrap-to-0 at the ceiling despite a u64::MAX claim"
        );
    }

    #[test]
    fn saturating_add_plateau_self_heals_via_clamp() {
        let mut w = InventoryWindow::new();
        // Simulate an offset already stuck near the u32 plateau (e.g. from a
        // pre-clamp binary). A huge claim now WRAPS instead of pinning, because
        // saturating_add lands at u32::MAX which is >= the clamped total.
        w.advance("content", u32::MAX - 1, u64::MAX);
        assert_eq!(
            w.offset_for("content"),
            0,
            "a plateaued offset self-heals to 0 under the clamp"
        );
    }

    #[test]
    fn separate_tables_have_independent_offsets() {
        let mut w = InventoryWindow::new();
        let page = u32::try_from(PROJECTION_INVENTORY_CAP).unwrap();
        w.advance("content", 0, u64::from(page) * 3);
        assert_eq!(w.offset_for("content"), page);
        assert_eq!(
            w.offset_for("rea_commitments"),
            0,
            "advancing one table must not move another"
        );
    }
}

/// One discovery pass over BOTH reconcile arms (REA + content). Conductor-free:
/// this is the per-tick outbound view-federation ask that must fire from boot,
/// independent of the lamad bridge. Returns the [`SweepPlan`] the heal leg
/// consumes; the heal leg is scheduled separately (single-flight) so a multi-hour
/// heal never starves this cadence.
///
/// `window` carries the rotating per-table inventory offset ACROSS sweeps (owned
/// by the caller's discovery loop), so successive sweeps window across a corpus
/// larger than the responder's page cap rather than re-diffing only the hot set.
pub async fn run_discovery(
    p2p: &dyn ReconcilePeers,
    pool: &DbPool,
    window: &mut InventoryWindow,
    misses: &mut MissLedger,
) -> SweepPlan {
    // Re-source the dormancy schedule before the arms run, so
    // MISS_DORMANCY_BASE_SECONDS / MISS_DORMANCY_CAP_SECONDS are honestly HOT on
    // a RUNNING node rather than captured once at spawn.
    misses.set_schedule(DormancySchedule::from_config());
    // Execution receipts from the previous heal leg land BEFORE any admit, so
    // an owed re-admission read that was executed is not offered again.
    misses.absorb_receipts();
    let mut rea = discover_rea(p2p, pool, window, misses).await;
    let content = discover_content(p2p, pool, window, misses).await;
    let collectives = discover_collectives(p2p, pool, window, misses).await;
    let participations =
        crate::p2p::participations_reconcile::discover_participations(p2p, pool, window, misses)
            .await;
    let humans = crate::p2p::humans_reconcile::discover_humans(p2p, pool, window, misses).await;

    // Persistent known-gap / known-divergent gauges, hosted on `misses`
    // (`MissLedger::tracked` / `divergent_tracked`) — published HERE, not in
    // `run_heal`, because `misses` is owned here and every arm has just run,
    // so this publishes even when the lamad bridge is down and no heal leg
    // runs at all (unlike the per-sweep gauges in `run_heal`, which need a
    // conductor-adjudicated `divergent_refused` half).
    for (stream, table) in [
        ("rea", PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS),
        ("content", PROJECTION_INVENTORY_TABLE_CONTENT),
        ("collectives", PROJECTION_INVENTORY_TABLE_COLLECTIVES),
        ("participations", PROJECTION_INVENTORY_TABLE_PARTICIPATIONS),
        ("humans", PROJECTION_INVENTORY_TABLE_HUMANS),
    ] {
        let known_divergent = misses.divergent_tracked(table);
        let known_gaps = misses.tracked(table).saturating_sub(known_divergent);
        crate::metrics::set_projection_reconcile_known_gauges(
            stream,
            known_gaps as u64,
            known_divergent as u64,
        );
        // Drain the miss-ledger's per-sweep facts for EVERY stream (so the
        // re-admission counter can never double-count a rung across sweeps) and
        // carry the REA arm's share to its heal-leg roll-up line, which is the
        // one place the dormant arm becomes readable without per-id logs.
        let facts = misses.take_sweep_facts(table);
        for (rung, count) in &facts.readmissions_by_rung {
            crate::metrics::add_projection_miss_readmissions(stream, rung, *count);
        }
        crate::metrics::add_projection_miss_owed(stream, facts.owed_reoffered, facts.owed_expired);
        if table == PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS {
            rea.miss_facts = facts;
        }
    }

    tracing::info!(
        target: "elohim_storage::projection_reconcile",
        rea_peers_asked = rea.peers_asked,
        rea_ids_discovered = rea.ids_discovered,
        rea_gaps = rea.tracker.counts().pending,
        rea_divergent_anchor = rea.divergent_anchor,
        rea_divergent_state = rea.divergent_state,
        rea_divergent_refused = rea.divergent_refused,
        rea_exhausted = rea.exhausted_persistent,
        rea_local_total = rea.local_total,
        content_peers_asked = content.peers_asked,
        content_ids_discovered = content.ids_discovered,
        content_gaps = content.tracker.counts().pending,
        content_divergent_anchor = content.divergent_anchor,
        content_divergent_refused = content.divergent_refused,
        content_exhausted = content.exhausted_persistent,
        content_local_anchored = content.local_anchored,
        collectives_peers_asked = collectives.peers_asked,
        collectives_ids_discovered = collectives.ids_discovered,
        collectives_gaps = collectives.tracker.counts().pending,
        collectives_divergent_cid = collectives.divergent_cid,
        collectives_local_anchored = collectives.local_anchored,
        participations_peers_asked = participations.peers_asked,
        participations_ids_discovered = participations.ids_discovered,
        participations_gaps = participations.tracker.counts().pending,
        participations_local_anchored = participations.local_anchored,
        humans_peers_asked = humans.peers_asked,
        humans_ids_discovered = humans.ids_discovered,
        humans_key_divergent = humans.key_divergent,
        humans_missing_local = humans.missing_local,
        humans_local_bound = humans.local_bound,
        "projection-reconcile: discovery complete (heal scheduled separately)"
    );

    SweepPlan {
        rea,
        content,
        collectives,
        participations,
        humans,
        receipts: misses.read_receipts(),
    }
}

/// One heal pass over BOTH arms, consuming a [`SweepPlan`] from [`run_discovery`].
/// Requires the lamad bridge (`hc`); the caller only invokes this once the bridge
/// is up and no other heal is in flight (see [`heal_decision`]). Publishes the
/// sweep status snapshot. Row content comes EXCLUSIVELY from the own conductor;
/// both upsert paths are idempotent, so a heal is safe under duplicate delivery.
///
/// The content arm also runs the sweep-driven [`witness_bootstrap`] step (GAP
/// 1.5): it authors a notarized head for local rows born un-witnessed
/// (bulk-seeded, `dht_anchor_hash` NULL) so they can green. It rides this leg's
/// single-flight guard + OnceLock conductor gate — never running bridge-absent
/// or concurrently — and publishes its progress to `provide_state`.
/// `trust` is the declared-stakes seam (Q7). `TrustGradient::inert()` is the
/// behavior-neutral default and is what a node with no `ManifestStakesResolver`
/// passes; `TrustGradient::declared(..)` joins the boot-resolved resolver to
/// `DeclaredStakesPricer`, which still answers `FullChain` at every stage that
/// is not an explicit `Simulacra` declaration.
pub async fn run_heal(
    plan: SweepPlan,
    hc: &Arc<HcClient>,
    pool: &DbPool,
    state: &ProjectionReconcileState,
    provide_state: &ProvideLoopState,
    p2p: &dyn ReconcilePeers,
    trust: &crate::trust::TrustGradient<'_>,
) {
    let SweepPlan {
        rea,
        content,
        collectives,
        participations,
        humans,
        receipts,
    } = plan;
    // Bounded heal pacing (per-row transient retry + per-leg wall-clock budget).
    // REA runs FIRST with its own reserved budget so its small backlog is never
    // starved behind the large content queue (the incident).
    let pacing = HealPacing::default();
    // ONE process-lifetime resolver (see `head_batch_resolver`), borrowed by the
    // two head-plane arms below.
    let resolver: &dyn crate::services::head_batch_resolver::HeadBatchResolver =
        head_batch_resolver(hc).as_ref();
    let ReaDiscovery {
        mut tracker,
        discovered_by,
        divergent_ids: rea_divergent_ids,
        peers_asked,
        ids_discovered,
        divergent_anchor: rea_divergent,
        divergent_state: rea_divergent_state,
        exhausting_divergent: rea_exhausting_divergent,
        heal_evidence: rea_heal_evidence,
        divergent_refused: rea_divergent_refused,
        exhausted_persistent: rea_exhausted,
        local_total,
        measured: rea_measured,
        miss_facts: rea_miss_facts,
    } = rea;
    // Publish the last-sweep gauges BEFORE heal (discovered gaps + local rows), so
    // convergence is watchable on `/metrics` without tailing Loki. `exhausted` is
    // the CROSS-SWEEP ledger count, not the per-sweep tracker's (which is
    // structurally 0 — the tracker is rebuilt every sweep).
    //
    // The `measured` gauge is set UNCONDITIONALLY; the value gauges below are
    // gated on it. An arm that short-circuited (DB blip, zero peers answered)
    // returns `ReaDiscovery::empty()` — all-zero counts indistinguishable from
    // a healthy in-sync arm — so publishing them anyway would write a FALSE
    // zero over the prior sample. Skipping the write leaves the prior sample
    // standing, which is honest: "unmeasured" is not "converged".
    crate::metrics::set_projection_reconcile_measured("rea", rea_measured);
    if rea_measured {
        crate::metrics::set_projection_reconcile_gauges(
            "rea",
            tracker.counts().pending as u64,
            local_total as u64,
            rea_exhausted as u64,
            // `divergent` is the TOTAL across both compared axes. Folding state
            // divergence in is strictly STRICTER: a class that used to read as
            // convergence now blocks it, which is the point. The anchor-only
            // share stays recoverable as `divergent - state_divergent`.
            rea_divergent.saturating_add(rea_divergent_state) as u64,
            rea_divergent_refused as u64,
        );
        crate::metrics::set_projection_reconcile_state_divergent("rea", rea_divergent_state as u64);
    }
    let ReaHealOutcome {
        counts,
        divergent_refused: rea_refused_by_conductor,
    } = heal_rea(
        &mut tracker,
        ReaHealContext {
            discovered_by: &discovered_by,
            divergent_ids: &rea_divergent_ids,
            exhausting_divergent: &rea_exhausting_divergent,
            heal_evidence: &rea_heal_evidence,
            miss_facts: &rea_miss_facts,
        },
        hc,
        pool,
        &pacing,
        &receipts,
    )
    .await;
    // The arm's FULL adjudication: the discovery-side retry-exhausted share plus
    // the heal-side own-conductor-confirms-the-held-anchor share. The two buckets
    // partition the divergence set (an exhausted id never reaches the heal leg),
    // so the sum can never exceed `rea_divergent`.
    let rea_divergent_refused = rea_divergent_refused.saturating_add(rea_refused_by_conductor);
    // Re-publish ONLY the refused gauge: the heal leg just learned the second
    // half of it, and the pre-heal call above could not know it. The other REA
    // gauges keep their discovery-time values (the heal leg is the thing they
    // are measured against).
    crate::metrics::set_projection_reconcile_divergent_refused("rea", rea_divergent_refused as u64);

    let ContentDiscovery {
        tracker: mut content_tracker,
        discovered_by: content_discovered_by,
        divergent_anchor: content_divergent,
        divergent_refused: content_divergent_refused,
        exhausted_persistent: content_exhausted,
        peers_asked: content_peers_asked,
        ids_discovered: content_ids_discovered,
        local_anchored,
        peer_head_hints,
        divergent_actionable_advertisers,
        measured: content_measured,
    } = content;
    // Same measured-gate as the REA arm above (see its comment for the why).
    crate::metrics::set_projection_reconcile_measured("content", content_measured);
    if content_measured {
        crate::metrics::set_projection_reconcile_gauges(
            "content",
            content_tracker.counts().pending as u64,
            local_anchored as u64,
            content_exhausted as u64,
            content_divergent as u64,
            content_divergent_refused as u64,
        );
    }
    let ContentHealOutcome {
        healed: content_healed,
        conductor_missing: content_missing,
        ghost_candidates,
        ghost_replayed,
        adopt_candidates,
    } = heal_content(
        &mut content_tracker,
        &content_discovered_by,
        pool,
        &pacing,
        &peer_head_hints,
        &divergent_actionable_advertisers,
        resolver,
        &receipts,
    )
    .await;

    // Collectives arm — LAST, with its own reserved budget, so it can never
    // starve REA or content (both of which carry the fleet's real backlog).
    let CollectivesDiscovery {
        tracker: mut collectives_tracker,
        alias_by_cid,
        discovered_by: collectives_discovered_by,
        divergent_cid: collectives_divergent,
        exhausted_persistent: collectives_exhausted,
        peers_asked: collectives_peers_asked,
        ids_discovered: collectives_ids_discovered,
        local_anchored: collectives_local_anchored,
        measured: collectives_measured,
    } = collectives;
    // The collectives arm's divergence is refused BY CONSTRUCTION — a divergent
    // cid is counted and WARN-logged but never enqueued (no declaration-ordering
    // column exists to prove a forward move), so all of it is adjudicated. It
    // does not fold into `publish_sweep` at all; this gauge is its only surface.
    // Same measured-gate as the REA arm above (see its comment for the why).
    crate::metrics::set_projection_reconcile_measured("collectives", collectives_measured);
    if collectives_measured {
        crate::metrics::set_projection_reconcile_gauges(
            "collectives",
            collectives_tracker.counts().pending as u64,
            collectives_local_anchored as u64,
            collectives_exhausted as u64,
            collectives_divergent as u64,
            collectives_divergent as u64,
        );
    }
    let CollectivesHealOutcome {
        healed: collectives_healed,
        conductor_missing: collectives_missing,
    } = heal_collectives(
        &mut collectives_tracker,
        &alias_by_cid,
        &collectives_discovered_by,
        hc,
        pool,
        &pacing,
        &receipts,
    )
    .await;

    // Participations arm — LAST, with its own reserved budget, for the same
    // reason the collectives arm runs before it: the corpus is tiny and the
    // arms ahead of it carry the fleet's real backlog. This arm has NO
    // divergence class (the anchor IS the row key), so its gauges publish
    // zero divergence honestly rather than folding a term that cannot exist.
    let crate::p2p::participations_reconcile::ParticipationsDiscovery {
        tracker: mut participations_tracker,
        discovered_by: participations_discovered_by,
        exhausted_persistent: participations_exhausted,
        peers_asked: participations_peers_asked,
        ids_discovered: participations_ids_discovered,
        local_anchored: participations_local_anchored,
        measured: participations_measured,
    } = participations;
    // Same measured-gate as the REA arm above (see its comment for the why).
    crate::metrics::set_projection_reconcile_measured("participations", participations_measured);
    if participations_measured {
        crate::metrics::set_projection_reconcile_gauges(
            "participations",
            participations_tracker.counts().pending as u64,
            participations_local_anchored as u64,
            participations_exhausted as u64,
            0,
            0,
        );
    }
    let crate::p2p::participations_reconcile::ParticipationsHealOutcome {
        healed: participations_healed,
        conductor_missing: participations_missing,
    } = crate::p2p::participations_reconcile::heal_participations(
        &mut participations_tracker,
        &participations_discovered_by,
        hc,
        pool,
        &pacing,
        &receipts,
    )
    .await;

    // Humans arm — LAST. Bounded by construction rather than by a wall-clock
    // budget: its heal is ONE membership-truth pass for the whole leg, not a
    // per-row conductor round-trip, so there is no queue here to starve or be
    // starved by. Its divergence class is the identity BINDING, and it writes
    // no key of its own — see `p2p::humans_reconcile`.
    let crate::p2p::humans_reconcile::HumansDiscovery {
        tracker: mut humans_tracker,
        discovered_by: humans_discovered_by,
        peer_key: _humans_peer_key,
        missing_local: humans_missing_local,
        key_divergent: humans_key_divergent,
        exhausted_persistent: humans_exhausted,
        peers_asked: humans_peers_asked,
        ids_discovered: humans_ids_discovered,
        local_bound: humans_local_bound,
        measured: humans_measured,
    } = humans;
    // Same measured-gate as the REA arm above (see its comment for the why).
    crate::metrics::set_projection_reconcile_measured("humans", humans_measured);
    if humans_measured {
        crate::metrics::set_projection_reconcile_gauges(
            "humans",
            humans_tracker.counts().pending as u64,
            humans_local_bound as u64,
            humans_exhausted as u64,
            // Every gap this arm admits IS a divergence (a binding disagreement),
            // so `divergent` is the key-divergent count. `divergent_refused` is
            // published AFTER the heal, once the membership pass has said which
            // of them it ABSTAINED on — the only honest moment to know it.
            humans_key_divergent as u64,
            0,
        );
    }
    let crate::p2p::humans_reconcile::HumansHealOutcome {
        healed: humans_healed,
        unresolved: humans_unresolved,
    } = crate::p2p::humans_reconcile::heal_humans(
        &mut humans_tracker,
        &humans_discovered_by,
        hc,
        pool,
        &receipts,
    )
    .await;
    // A binding the membership pass ABSTAINED on is adjudicated, not undone
    // work: the conductor's household read was ambiguous / incomplete / carried
    // a withdrawal, and superseding on a guess would mis-attribute one human's
    // shards and commitments to another. Publishing it as refused keeps a
    // correct abstention from pinning `converged` at 0 forever — the same
    // discipline the content arm's `refused_declared` share carries.
    if humans_measured {
        crate::metrics::set_projection_reconcile_divergent_refused(
            "humans",
            humans_unresolved as u64,
        );
    }

    // ADOPT-BEFORE-AUTHOR context for BOTH witness sweeps below. They are the
    // two paths that MINT roots, so they are the two that must first ask whether
    // a canonical head already exists. The fetcher rides the same view-federation
    // plane the inventory hints came from.
    let head_record_fetcher = PeerHeadRecordFetcher::new(p2p);
    let adopt = crate::services::head_adoption::AdoptContext {
        hints: &peer_head_hints,
        fetcher: Some(&head_record_fetcher),
        contest_enabled: crate::config::contest_two_way_declared_enabled(),
        divergent_advertisers: &divergent_actionable_advertisers,
        contest_divergent_enabled: crate::config::contest_undeclared_divergence_enabled(),
        bytes: crate::services::courier_obey::node_byte_presence(),
    };

    // Deferred adoptions FIRST: these are ids the heal leg just refused to
    // GapFill, and they are unreachable by both witness sweeps below (anchored,
    // and conductor-resolvable). Running them here is what turns the refusal
    // into convergence rather than into a permanent gap.
    adopt_deferred_heads(
        hc,
        pool,
        &adopt_candidates,
        &adopt,
        &pacing,
        resolver,
        trust,
    )
    .await;

    // GAP 1.5: green the un-witnessed seeded corpus. Composed onto (not forked
    // from) the content arm — same conductor gate + single-flight guard.
    witness_bootstrap(hc, pool, provide_state, &adopt, &pacing).await;

    // Ghost-anchor witness: the NULL-anchor sweep above cannot see rows whose
    // anchor string outlived its conductor incarnation. Runs on the same leg,
    // fed by the conductor answers the heal already paid for.
    witness_ghost_anchors(
        hc,
        pool,
        &ghost_candidates,
        &ghost_replayed,
        &adopt,
        &pacing,
        resolver,
    )
    .await;

    // Publish the WHOLE sweep (F-D, 2026-08-01): every arm's post-heal counts
    // folded, alongside the divergent-anchor counter that already folded across
    // arms. Before this the published counts were the REA arm's ALONE, so a
    // content backlog of thousands of un-healed gaps could not move `converged`
    // in either direction — the arm carrying the fleet's real work was invisible
    // to the gauge an SLO is offered over. See [`fold_arm_counts`] for what the
    // fold does and does not set aside.
    //
    // Kept under its own name: the `heal complete` log below reports the REA
    // arm's `counts` beside per-arm content/collectives fields, and silently
    // folding that field would make an arm-scoped log line read as a sweep-scoped
    // one.
    let sweep_counts = fold_arm_counts(&[
        counts,
        content_tracker.counts(),
        collectives_tracker.counts(),
        participations_tracker.counts(),
        humans_tracker.counts(),
    ]);
    // MEASURED precondition (the N2 false-green): every arm short-circuits to an
    // `empty()` discovery on a DB/query error, and those all-zero counts reach
    // `publish_sweep` looking exactly like a healthy in-sync sweep. Requiring
    // that every arm observed its state AND that at least one peer was asked is
    // what keeps "could not measure" from publishing as "converged".
    let measured = rea_measured
        && content_measured
        && collectives_measured
        && participations_measured
        && humans_measured
        && peers_asked > 0;
    state
        .publish_sweep(
            sweep_counts,
            peers_asked,
            rea_divergent + rea_divergent_state + content_divergent,
            rea_divergent_refused + content_divergent_refused,
            measured,
        )
        .await;

    tracing::info!(
        target: "elohim_storage::projection_reconcile",
        peers_asked,
        ids_discovered,
        healed = counts.completed,
        conductor_missing = counts.failed,
        divergent_anchor = rea_divergent,
        divergent_state = rea_divergent_state,
        divergent_refused = rea_divergent_refused,
        local_total,
        caught_up = counts.caught_up,
        content_peers_asked,
        content_ids_discovered,
        content_healed,
        content_missing,
        content_divergent_anchor = content_divergent,
        content_local_anchored = local_anchored,
        collectives_peers_asked,
        collectives_ids_discovered,
        collectives_healed,
        collectives_missing,
        collectives_divergent_cid = collectives_divergent,
        collectives_local_anchored,
        participations_peers_asked,
        participations_ids_discovered,
        participations_healed,
        participations_missing,
        participations_local_anchored,
        humans_peers_asked,
        humans_ids_discovered,
        humans_key_divergent,
        humans_missing_local,
        humans_healed,
        humans_unresolved,
        humans_local_bound,
        "projection-reconcile: heal complete"
    );

    // ANCHOR-VERIFY — the tail of this single-flight leg, so it never runs
    // bridge-absent or beside a heal. The arms above only revisit rows that
    // are un-anchored or divergent; this asks the own conductor about a
    // bounded page of anchored rows nothing else will ever ask about, and
    // marks `live` the ones it confirms. Never moves a head.
    crate::p2p::anchor_verify::run_pass(resolver, pool, pacing.batch_extern_budget).await;
}

/// Witness-bootstrap (GAP 1.5): author a notarized head through the conductor for
/// local content rows born un-witnessed — bulk-seeded diesel-direct rows with
/// `dht_anchor_hash IS NULL` and no conductor record, which can otherwise never
/// reach `trust=green`.
///
/// Composes the proven [`reanchor_backfill::run_once`] mechanism rather than
/// forking a new authoring path (the backlog's "compose, don't fork"):
/// - **Once-per-id guard.** `run_once` authors via `create_content`, which the
///   `content_store` zome REFUSES for a duplicate id; the already-exists branch
///   recovers and stamps the EXISTING anchor instead of minting a second head.
///   So a re-run over an already-witnessed row stamps (not authors), and a
///   transient/bridge error stays a retryable failure — never a fabricated or
///   duplicate head. (The classifier is [`reanchor_backfill::decide_outcome`].)
/// - **Eligibility.** Honors the existing heal/stamp path's reach filter
///   (`CORE_REACH_LEVELS`) — un-widened; non-canonical reach is skipped, not
///   authored.
/// - **Pacing.** Bounded to [`WITNESS_MAX_PER_TICK`] rows per tick with a
///   per-item delay, so a large corpus greens over many ticks. No concurrency.
///
/// Runs only inside [`run_heal`], so the OnceLock conductor gate + single-flight
/// guard already guarantee it never fires bridge-absent or concurrently.
async fn witness_bootstrap(
    hc: &Arc<HcClient>,
    pool: &DbPool,
    provide_state: &ProvideLoopState,
    adopt: &crate::services::head_adoption::AdoptContext<'_>,
    pacing: &HealPacing,
) {
    // A lamad-scoped ContentService drives the canonical re-anchor path
    // (`update_via_conductor` null-anchor branch). The EventBus is a throwaway:
    // the only event this path emits is `ContentUpdated` (cache invalidation);
    // re-anchoring is a projection write, and content bytes are unchanged, so a
    // dropped invalidation only defers a trust-label refresh to the next read.
    let content_service = crate::services::ContentService::new(
        pool.clone(),
        crate::db::AppContext::default_lamad(),
        Arc::new(crate::services::events::EventBus::new()),
    );
    let cfg = crate::services::reanchor_backfill::ReanchorConfig {
        max_per_sweep: pacing.witness_max_per_tick,
        // ZERO: the per-item sleep was deleted by L1 (see the note where
        // `WITNESS_ITEM_DELAY` used to live). This sweep's real bounds are
        // `max_per_sweep` and the wall clock below.
        item_delay: Duration::ZERO,
    };
    // Wall-clock bound (see WITNESS_SWEEP_BUDGET): on elapse the run_once future
    // is dropped, cancelling any in-flight (possibly hung) conductor call, so the
    // heal leg's single-flight guard always releases. The sweep is idempotent and
    // resumes next tick.
    let sweep = crate::services::reanchor_backfill::run_once(
        pool,
        &content_service,
        hc,
        provide_state,
        &cfg,
        adopt,
    );
    match tokio::time::timeout(pacing.witness_sweep_budget, sweep).await {
        Ok(Ok(report)) if report.candidates > 0 => {
            crate::metrics::add_content_witness_authored(report.reanchored as u64);
            tracing::info!(
                target: "elohim_storage::projection_reconcile",
                candidates = report.candidates,
                authored = report.reanchored,
                already_witnessed = report.already_anchored,
                adopted = report.adopted,
                held = report.held,
                skipped = report.skipped,
                failed = report.failed,
                remaining = report.remaining,
                "projection-reconcile[witness]: authored notarized heads for un-witnessed seeded content"
            );
        }
        Ok(Ok(_)) => {
            // No un-witnessed rows — the seeded corpus is fully witnessed.
        }
        Ok(Err(e)) => {
            // No result was published: say the standing snapshot is a sweep
            // older rather than leaving it to read as current.
            provide_state.note_reanchor_sweep_abandoned().await;
            tracing::warn!(
                target: "elohim_storage::projection_reconcile",
                error = %e,
                "projection-reconcile[witness]: sweep failed (non-fatal, retried next tick)"
            );
        }
        Err(_elapsed) => {
            // The dropped future never reached its recount or its publish.
            provide_state.note_reanchor_sweep_abandoned().await;
            tracing::warn!(
                target: "elohim_storage::projection_reconcile",
                budget_secs = pacing.witness_sweep_budget.as_secs(),
                "projection-reconcile[witness]: sweep exceeded wall-clock budget \
                 (likely a slow/saturated conductor) — abandoned, single-flight guard \
                 released, resumes next tick"
            );
        }
    }
}

/// What one content heal leg produced: convergence counts plus the
/// ghost-anchor candidate set the leg's own conductor answers exposed.
struct ContentHealOutcome {
    /// Rows whose head actually MOVED to the own conductor's answer.
    healed: usize,
    /// Gaps the own conductor could not resolve at all (`Ok(None)`).
    conductor_missing: usize,
    /// Ids the own conductor could not resolve — the ghost-anchor candidate
    /// set, narrowed to the truly-anchored rows by [`witness_ghost_anchors`].
    ghost_candidates: Vec<String>,
    /// The subset of `ghost_candidates` that entered from the backoff REPLAY
    /// (`heal_backoff::should_replay`) — a CACHED absence, not an answer this
    /// sweep. Such rows may still be re-authored, but never stamped `dead`: a
    /// dead verdict needs a fresh conductor answer in the same sweep (site 5 of
    /// the dead-anchor wedge, 2026-10-07).
    ghost_replayed: std::collections::HashSet<String>,
    /// Ids whose `GapFill` was SKIPPED because it would have self-elected over a
    /// peer's advertised declaration ([`gapfill_would_self_elect`]). Handed to
    /// [`adopt_deferred_heads`] in the same sweep.
    ///
    /// Collected here rather than adopted inline for the same reason
    /// `ghost_candidates` is: the heal leg has no fetcher (the head-record
    /// transport is assembled in [`run_heal`] alongside the peer hints), and the
    /// answer this leg already paid for is enough to classify without re-probing.
    ///
    /// Carries that answer with each id (see [`AdoptCandidate`]) so the adopt arm
    /// can take `AdoptLocal` on a canonical one instead of asserting absence.
    adopt_candidates: Vec<AdoptCandidate>,
}

/// The ghost ids whose absence was answered THIS sweep — the only ones the
/// ghost-witness may stamp `dead` (site 5). Pure; order follows `ghosts`.
fn fresh_ghost_ids(
    ghosts: &[(String, String, String)],
    replayed: &std::collections::HashSet<String>,
) -> Vec<String> {
    ghosts
        .iter()
        .map(|(id, _, _)| id)
        .filter(|id| !replayed.contains(*id))
        .cloned()
        .collect()
}

/// Ghost-anchor witness: author a local notarized head for rows whose SQL
/// projection claims a `dht_anchor_hash` that this node's OWN conductor cannot
/// resolve.
///
/// ## The blind spot this closes
///
/// [`witness_bootstrap`] (GAP 1.5) greens rows born un-witnessed — `dht_anchor_
/// hash IS NULL`. But an anchor string can also outlive the conductor
/// incarnation that authored it: a DHT reset / reinstall / re-key wipes
/// conductor state while the SQLite projection persists on its PVC. The row
/// then carries a NON-NULL anchor that resolves to nothing locally — a GHOST.
/// It is invisible to the NULL-anchor sweep, so it can never green, and every
/// canonical-head declaration against it is refused by the zome with
/// `declare_canonical_head: no content found for id '<id>'` (the first gate,
/// `gather_content_chain`, needs a LOCAL `IdToContent` link — and on a full-arc
/// fleet every `get_links` is local-only, so a gossip gap reads as absence).
///
/// ## Why `Ok(None)` from the own conductor is the honest classifier
///
/// `content_store::resolve_content_head` returns `Ok(None)` ONLY when BOTH the
/// cross-root canonical link AND the per-root chain are locally absent — it
/// never fabricates (unlike `get_content_by_id`, which has a v1-healing
/// fallback). Combined with "the row is present AND anchored" (the focused
/// [`anchored_content_reaches_for_ids`] query), that is exactly the ghost class:
///
/// - present + NULL anchor  → [`witness_bootstrap`] already owns it (excluded).
/// - absent                 → the acquisition plane's job; never fabricated.
/// - present + real anchor  → the conductor answers `Some`; never a candidate.
///
/// **Safety property (heal-fills-never-moves).** A row that has genuinely
/// ADOPTED a live canonical head can never reach this path: its conductor holds
/// the canonical link, so `resolve_content_head` answers `Some(canonical)` and
/// the id is healed, not classified as a ghost. The write this path performs is
/// `create_content` through the OWN conductor — the own-authored Declare-class
/// channel `upsert_with_anchor` already implements for `witness_bootstrap`, not
/// a heal stamp. It replaces an unverifiable hash with one this node authored
/// and can prove; a later canonical declaration (always Declare mode) still
/// wins outright.
///
/// ## Bounds
///
/// Reuses [`WITNESS_MAX_PER_TICK`] / [`WITNESS_ITEM_DELAY`] /
/// [`WITNESS_SWEEP_BUDGET`], and the same `CORE_REACH_LEVELS` /
/// `is_canonical_content_type` guards the re-anchor path uses (a
/// non-canonical reach or content_type is not re-authorable and would fail
/// every sweep forever). Self-terminating: once authored, the conductor
/// resolves the id and it is never a candidate again.
///
/// ## Round-trips
///
/// TWO-PHASE, the same shape [`adopt_deferred_heads`] uses. Phase 1 resolves
/// the whole tick's elections in a handful of BATCHED calls
/// ([`batch_probe_elections`]); phase 2 runs the per-item loop it always ran,
/// handed the answer instead of buying it. Before this, every ghost that
/// reached the obey arm spent its own single-id `resolve_canonical_election`
/// round-trip on the INTERACTIVE lane — up to `witness_max_per_tick` (200) per
/// tick, the dominant remaining per-id interactive demand on a saturated
/// conductor. The slice is untouched: this collapses round-trips, it does not
/// widen the sweep.
async fn witness_ghost_anchors(
    hc: &Arc<HcClient>,
    pool: &DbPool,
    candidates: &[String],
    replayed: &std::collections::HashSet<String>,
    adopt: &crate::services::head_adoption::AdoptContext<'_>,
    pacing: &HealPacing,
    resolver: &dyn crate::services::head_batch_resolver::HeadBatchResolver,
) {
    if candidates.is_empty() {
        return;
    }
    let app_ctx = crate::db::AppContext::default_lamad();

    // Narrow the conductor-missing set to rows that actually CLAIM an anchor.
    let ghosts: Vec<(String, String, String)> = {
        let mut conn = match pool.get() {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[ghost-witness]: db conn failed; skipping");
                return;
            }
        };
        match crate::db::content_diesel::anchored_content_reaches_for_ids(
            &mut conn, &app_ctx, candidates,
        ) {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[ghost-witness]: candidate query failed; skipping");
                return;
            }
        }
    };
    if ghosts.is_empty() {
        return;
    }

    // ── RECORD THE LIVENESS VERDICT ─────────────────────────────────────────
    //
    // `ghosts` IS the dead-anchor set, and it costs nothing extra to say so:
    // these ids are anchored (the query above filtered `dht_anchor_hash IS NOT
    // NULL`) AND this conductor answered ABSENT for them (that is what put them
    // in `ghost_candidates`). The verdict rides the round-trip `heal_content`
    // already paid — the read path must NEVER buy its own.
    //
    // Why this matters (2026-08-21 re-key RCA): before this, the sweep tried to
    // re-author these rows and, when that did not land, left them looking
    // exactly like healthy rows — `dht_anchor_hash` set, `trust: "notarized"`,
    // invisible to `reanchor_backfill`'s NULL-anchor selection. Persisting the
    // verdict makes a dead anchor say so on the read AND puts the row on the
    // heal loop's second arm (`list_dead_anchor_content_ids`), so a re-author
    // that fails this tick is retried instead of forgotten.
    //
    // FRESH ANSWERS ONLY (site 5, 2026-10-07). `heal_content`'s backoff replay
    // can put an id here from a CACHED absence rather than a call this sweep
    // (bounded by `config::heal_missing_backoff_window`). A cached absence may
    // still route the row to the author path below — that is the replay's
    // purpose — but it never WRITES a death certificate: `dead` is persisted
    // with no expiry and only a re-author clears it, so stamping it from a
    // replay re-kills rows on the strength of an answer nobody gave this sweep.
    // A replayed id that is still absent is re-asked once its backoff lapses,
    // and is stamped then, on that fresh answer.
    let ghost_ids: Vec<String> = fresh_ghost_ids(&ghosts, replayed);
    if !ghost_ids.is_empty() {
        match pool.get() {
            Ok(mut conn) => {
                match crate::db::content_diesel::mark_anchor_state(
                    &mut conn,
                    &app_ctx,
                    &ghost_ids,
                    crate::db::content_diesel::AnchorState::Dead,
                ) {
                    Ok(n) if n > 0 => tracing::warn!(
                        marked = n,
                        "projection-reconcile[ghost-witness]: rows anchored to actions this \
                         conductor cannot resolve — marked dead (read surface downgrades from \
                         notarized; queued for re-authoring under the current key)"
                    ),
                    Ok(_) => {}
                    // Non-fatal by design: failing to RECORD the verdict must
                    // never stop the sweep from acting on it.
                    Err(e) => tracing::warn!(
                        error = %e,
                        "projection-reconcile[ghost-witness]: could not record dead-anchor verdict"
                    ),
                }
            }
            Err(e) => tracing::warn!(
                error = %e,
                "projection-reconcile[ghost-witness]: db conn failed for dead-anchor verdict"
            ),
        }
    }

    // RECEIVER GUARD. Re-authoring a ghost mints a root under THIS peer's key.
    // That is this peer's to do only for rows it authored; a ghost that arrived
    // from a peer (its anchor is the author's action) waits to adopt the
    // author's root instead. Partitioned AFTER the dead verdict above (the
    // verdict is true either way) and BEFORE phase 1, so a held ghost is never
    // paid an election probe. A failed lookup holds the whole tick (fail
    // closed) — the sweep is idempotent and resumes next tick.
    let ghosts: Vec<(String, String, String)> = {
        let ids: Vec<String> = ghosts.iter().map(|(id, _, _)| id.clone()).collect();
        let authored = match pool.get() {
            Ok(mut conn) => {
                crate::db::content_diesel::locally_authored_ids(&mut conn, &app_ctx, &ids)
            }
            Err(e) => Err(crate::error::StorageError::Internal(format!(
                "Pool error: {e}"
            ))),
        };
        let authored = match authored {
            Ok(set) => set,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[ghost-witness]: local-authorship lookup failed; holding this tick");
                return;
            }
        };
        let (own, received): (Vec<_>, Vec<_>) = ghosts
            .into_iter()
            .partition(|(id, _, _)| authored.contains(id));
        if !received.is_empty() {
            crate::metrics::inc_reanchor_skipped_by(
                crate::metrics::ReanchorSkip::NotLocalAuthor,
                received.len() as u64,
            );
            tracing::info!(
                target: "elohim_storage::projection_reconcile",
                held_not_author = received.len(),
                "projection-reconcile[ghost-witness]: holding ghosts received from peers — \
                 their root is the author's to mint"
            );
        }
        own
    };
    if ghosts.is_empty() {
        return;
    }

    let content_service = crate::services::ContentService::new(
        pool.clone(),
        app_ctx,
        Arc::new(crate::services::events::EventBus::new()),
    );

    let total = ghosts.len();
    let held_for_issuer = ghosts
        .iter()
        .filter(|(_, _, kind)| kind.starts_with(crate::db::content_diesel::ATTESTATION_KIND_PREFIX))
        .count();
    let ghost_ctx = crate::db::AppContext::default_lamad();

    // ── PHASE 1: BATCH-PROBE THE ELECTIONS ───────────────────────────────────
    //
    // Every ghost that reaches the pre-flight below is probe-eligible BY
    // CONSTRUCTION (`LocalResolve::observed(None)` ⇒ no head answer ⇒
    // `head_adoption::should_probe_election(false)` is true), so the whole tick's
    // election reads are known up front and can be bought in 2–4 calls instead
    // of one per ghost. Scoped by [`ghost_probe_ids`] to exactly the ids the loop
    // will actually reach — the guarded-away rows are never paid for.
    //
    // Runs OUTSIDE `witness_sweep_budget` on purpose, mirroring
    // `adopt_deferred_heads`: the budget bounds the per-item loop, and each
    // batch call already carries its OWN in-wasm deadline
    // (`pacing.batch_extern_budget`) plus the in-leg retry ladder.
    let probe_ids = ghost_probe_ids(&ghosts, pacing.witness_max_per_tick);
    let elections = batch_probe_elections(resolver, pacing, &probe_ids, "ghost-witness").await;

    let sweep = async {
        let mut authored = 0usize;
        let mut already_anchored = 0usize;
        let mut skipped = 0usize;
        let mut failed = 0usize;
        let mut adopted = 0usize;
        let mut held = held_for_issuer;
        let mut held_unanswered = 0usize;
        let mut held_unbacked = 0usize;
        for (id, reach, content_type) in
            ghost_repair_candidates(&ghosts, pacing.witness_max_per_tick)
        {
            // Same guard as the re-anchor path: a reach outside the DNA-notarized
            // vocabulary can never be re-authored, so it would burn a conductor
            // round-trip every sweep forever.
            if !crate::generated_enums::CORE_REACH_LEVELS.contains(&reach.as_str()) {
                skipped += 1;
                tracing::warn!(
                    content_id = %id,
                    reach = %reach,
                    "projection-reconcile[ghost-witness]: skipping row with non-canonical reach (not re-authorable)"
                );
                continue;
            }
            // Symmetric guard: a content_type outside the vocabulary
            // Content::validate() accepts (see
            // `services::reanchor_backfill::is_canonical_content_type`) can
            // never be re-authored either — skip it loudly rather than
            // burning a conductor round-trip every sweep forever.
            if !crate::services::reanchor_backfill::is_canonical_content_type(content_type) {
                skipped += 1;
                tracing::warn!(
                    content_id = %id,
                    content_type = %content_type,
                    "projection-reconcile[ghost-witness]: skipping row with non-canonical content_type (not re-authorable)"
                );
                continue;
            }
            // ADOPT-BEFORE-AUTHOR PRE-FLIGHT. `LocalResolve::observed(None)` —
            // NOT `Probe`: a ghost candidate is BY CONSTRUCTION an id whose
            // `resolve_content_head` answered `Ok(None)` moments ago in
            // `heal_content`. Re-probing would burn a conductor round-trip per
            // ghost per sweep to re-learn an answer we already hold, and on a
            // saturated conductor that is exactly the cost that makes a heal leg
            // grind. So the local-DHT arm is pre-answered "nothing here" and the
            // pre-flight goes straight to the peer arm — which is the arm that
            // matters for a ghost, since another peer is usually the one holding
            // the crown this node was about to overwrite.
            //
            // PHASE 2's half of the two-phase split: hand the pre-flight the
            // election phase 1 already paid for, exactly as `adopt_deferred_heads`
            // does. The three states route identically to the single-id path they
            // replace:
            //   - `Some(Some(e))` — an election is visible; obey it.
            //   - `Some(None)`    — the conductor answered and holds no election
            //                       (the old `Ok(None)`): carry on with the normal
            //                       decision.
            //   - absent from the map — the batch never answered for this id
            //                       (`unattempted`, a per-item failure, or a
            //                       shared/call-level stop). `unresolved()` is the
            //                       old `Err` routing verbatim: no election in
            //                       hand, never a claim of absence, retried next
            //                       sweep. Deliberately NOT a per-id `Probe`
            //                       fallback — that would re-spend the up-to-200
            //                       interactive round-trips this arm just removed,
            //                       at the worst possible moment (a conductor that
            //                       had just failed a batch call).
            let election_resolve = election_resolve_for(&elections, id);
            // Q11 atomic timing budget: the whole per-candidate adopt/declare
            // decision — this is where the chain-head collision cost shows.
            let adopt_declare_started = std::time::Instant::now();
            let preflight = crate::chain_write_gate::as_writer(
                crate::chain_write_gate::WriterKind::SweepAdopt,
                crate::services::head_adoption::try_adopt_canonical_head_explained(
                    hc,
                    pool,
                    &ghost_ctx,
                    id,
                    crate::services::head_adoption::LocalResolve::observed(None),
                    election_resolve,
                    adopt,
                    // UNPRICED (Q7). The ghost sweep's whole population is rows the
                    // own conductor answered EMPTY for; its convergence depends on
                    // the very election probe and evidence fetch that
                    // `AcceptWithProvenance` skips, so pricing it cheap would be
                    // removing the arm's only evidence. Deliberately full chain at
                    // every stage.
                    crate::trust::PricedVerification::inert(),
                ),
            )
            .await;
            crate::metrics::observe_atom_duration(
                crate::metrics::ConvergenceAtom::AdoptDeclare,
                adopt_declare_started.elapsed(),
            );
            let pending_adopt = match preflight.outcome {
                crate::services::head_adoption::AdoptOutcome::Adopted => {
                    adopted += 1;
                    continue;
                }
                // Contest minted a DHT candidate and deliberately left the row
                // unchanged — counted with `held` here because, from the WITNESS
                // sweep's point of view, the outcome is identical: do not author.
                crate::services::head_adoption::AdoptOutcome::Held
                | crate::services::head_adoption::AdoptOutcome::Contested => {
                    held += 1;
                    if preflight.hold_basis
                        == Some(crate::services::head_adoption::HoldBasis::Unanswered)
                    {
                        held_unanswered += 1;
                    }
                    continue;
                }
                crate::services::head_adoption::AdoptOutcome::Author => None,
                // F5: the declaration is UNBACKED on this network — author the
                // row exactly as an undeclared ghost (the update below).
                crate::services::head_adoption::AdoptOutcome::AuthorUnbacked => {
                    held_unbacked += 1;
                    None
                }
                crate::services::head_adoption::AdoptOutcome::AuthorThenAdopt {
                    head_action_hash,
                    carried_record,
                    peer_id,
                } => Some((head_action_hash, carried_record, peer_id)),
            };

            // Empty patch on an ANCHORED row takes `update_via_conductor`'s
            // update branch; the zome refuses with "no Content entry found"
            // (there is no local chain), which trips that method's STALE-ANCHOR
            // HEAL: re-publish the full entry from the SQL row via
            // `create_content`. Composed, not forked.
            let empty_patch = crate::views::UpdateContentInputView {
                title: None,
                description: None,
                content_body: None,
                content_format: None,
                content_type: None,
                metadata: None,
                tags: None,
                reach: None,
                blob_cid: None,
                server_blob_cid: None,
                p2p_published_at: None,
            };
            // WHY NOW. This sweep's whole population is rows the own conductor
            // answered EMPTY for, and it re-authors PRESERVING the existing
            // declaration — so nothing here shows that a successful re-author
            // changes that answer. The FIRST re-author against the observation
            // carries a witness; it is deliberately never settled, so a repeat
            // for the same id reaches the gate as a machine on a timer and is
            // counted as declared debt until the loop is shown to terminate.
            let first_reauthor = crate::chain_write_gate::ChangeWitness::first_observation(
                "own conductor answered empty for an anchored row",
                id,
            );
            let result = crate::chain_write_gate::as_writer(
                crate::chain_write_gate::WriterKind::SweepReauthor,
                crate::chain_write_gate::with_change(
                    first_reauthor,
                    // PRESERVE: replacing an unresolvable anchor with one this node
                    // can prove is a heal. It must not also re-crown the row — that
                    // is what un-adopted a peer's canonical head on every restart.
                    content_service.update_via_conductor(
                        hc,
                        id,
                        empty_patch,
                        crate::db::content_diesel::HeadElection::PreserveExistingDeclaration,
                    ),
                ),
            )
            .await;
            match result {
                Ok(_) => authored += 1,
                Err(e) if crate::services::reanchor_backfill::is_already_anchored_error(&e) => {
                    match crate::chain_write_gate::as_writer(
                        crate::chain_write_gate::WriterKind::SweepReauthor,
                        content_service.project_existing_anchor(
                            hc,
                            id,
                            crate::db::content_diesel::HeadElection::PreserveExistingDeclaration,
                        ),
                    )
                    .await
                    {
                        Ok(true) => already_anchored += 1,
                        Ok(false) => {
                            held += 1;
                            continue;
                        }
                        Err(error) => {
                            failed += 1;
                            tracing::warn!(content_id = %id, %error, "ghost witness could not project the conductor's existing root");
                            continue;
                        }
                    }
                }
                Err(e) if crate::services::content_service::is_reauthor_forbidden(&e) => {
                    held += 1;
                    continue;
                }
                Err(e) => {
                    failed += 1;
                    if let Some(class) = classify_reauthor_failure_class(&e) {
                        crate::metrics::inc_content_witness_reauthor_failed(class);
                    }
                    tracing::warn!(content_id = %id, error = %e, "ghost re-author failed; retry next sweep");
                    continue;
                }
            }
            // CHAIN ARRIVAL — release any contest backoff standing
            // against this id. The adopt sweep ran EARLIER in this same
            // tick and may have just recorded `no_local_chain` for it;
            // that verdict is now false, and the next sweep should
            // contest rather than wait out the window.
            crate::services::contest_backoff::note_local_chain_arrived(id);
            // Same fact, the heal leg's ledger: a chain landing
            // falsifies any cached conductor-missing verdict, so the
            // next heal sweep resolves this id for real.
            crate::services::heal_backoff::note_resolved(id);
            // AUTHOR-THEN-ADOPT, second half: the conductor now has a
            // local chain, so the declaration it refused can land.
            if let Some((head_action_hash, carried_record, peer_id)) = pending_adopt {
                if crate::chain_write_gate::as_writer(
                    crate::chain_write_gate::WriterKind::SweepReauthor,
                    crate::services::head_adoption::finish_author_then_adopt(
                        hc,
                        pool,
                        &ghost_ctx,
                        id,
                        &head_action_hash,
                        carried_record,
                        &peer_id,
                    ),
                )
                .await
                    == crate::services::head_adoption::AdoptOutcome::Adopted
                {
                    adopted += 1;
                }
            }
        }
        (
            authored,
            already_anchored,
            skipped,
            failed,
            adopted,
            held,
            held_unanswered,
            held_unbacked,
        )
    };

    match tokio::time::timeout(pacing.witness_sweep_budget, sweep).await {
        Ok((
            authored,
            already_anchored,
            skipped,
            failed,
            adopted,
            held,
            held_unanswered,
            held_unbacked,
        )) => {
            crate::metrics::add_content_witness_authored(authored as u64);
            tracing::warn!(
                target: "elohim_storage::projection_reconcile",
                candidates = total,
                election_probes = probe_ids.len(),
                authored,
                already_anchored,
                held_for_issuer,
                skipped,
                failed,
                adopted,
                held,
                held_unanswered,
                held_unbacked,
                "projection-reconcile[ghost-witness]: authored local heads for rows whose claimed \
                 dht_anchor_hash this conductor cannot resolve (stale-anchor class)"
            );
        }
        Err(_elapsed) => {
            crate::metrics::inc_content_witness_sweep_abandoned();
            tracing::warn!(
                target: "elohim_storage::projection_reconcile",
                budget_secs = pacing.witness_sweep_budget.as_secs(),
                candidates = total,
                election_probes = probe_ids.len(),
                "projection-reconcile[ghost-witness]: sweep exceeded wall-clock budget \
                 (likely a slow/saturated conductor) — abandoned, resumes next sweep"
            );
        }
    }
}

/// The ids one ghost-witness tick will actually hand to the adopt pre-flight —
/// i.e. exactly the set [`witness_ghost_anchors`]'s phase 1 should buy elections
/// for.
///
/// Mirrors [`adopt_deferred_heads`]'s `probe_ids` scoping, one door over: there
/// the filter is `should_probe_election(head.is_some())`; here EVERY surviving
/// ghost is probe-eligible by construction (the sweep passes
/// `LocalResolve::observed(None)`, so `should_probe_election(false)` is `true`),
/// and what has to be filtered instead is the pair of guards the per-item loop
/// applies BEFORE the pre-flight.
///
/// Those two guards — non-canonical `reach`, non-canonical `content_type` — are
/// replayed here WITHOUT their `skipped` counter and warn logs; the loop keeps
/// sole ownership of those, so the sweep's accounting is byte-identical. This
/// function only decides what the batch pays for. `take` uses the same
/// `witness_max_per_tick` cast the loop does, so the two always agree on the
/// tick's slice.
fn ghost_probe_ids(ghosts: &[(String, String, String)], max_per_tick: i64) -> Vec<String> {
    ghost_repair_candidates(ghosts, max_per_tick)
        .filter(|(_, reach, content_type)| {
            crate::generated_enums::CORE_REACH_LEVELS.contains(&reach.as_str())
                && crate::services::reanchor_backfill::is_canonical_content_type(content_type)
        })
        .map(|(id, _, _)| id.clone())
        .collect()
}

/// A known attestation is held for its issuer before it consumes a repair slot.
fn ghost_repair_candidates(
    ghosts: &[(String, String, String)],
    max_per_tick: i64,
) -> impl Iterator<Item = &(String, String, String)> {
    ghosts
        .iter()
        .filter(|(_, _, kind)| {
            !kind.starts_with(crate::db::content_diesel::ATTESTATION_KIND_PREFIX)
        })
        .take(max_per_tick as usize)
}

/// How ONE advertised `(id, anchor, state)` triple classifies against the local
/// `rea_commitments` projection.
///
/// Two divergence axes, because a commitment carries two things a peer can
/// disagree with us about: WHICH DHT action its projection last saw
/// (`dht_anchor_hash`) and WHAT STANDING that commitment currently has
/// (`state`). Until 2026-09-12 only the first was compared, so a custody-blob
/// commitment could travel to every peer and then freeze at `proposed` while the
/// author graduated it to `active` — and this arm reported CONVERGED, because
/// the anchors matched. Rows converged; custody STANDING did not
/// (blob-durability DELTA 2026-09-12c, cause 1). Both axes are actionable and
/// both heal identically (re-read from the OWN conductor); they are named and
/// counted apart because they are different failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReaRowGap {
    /// No local row carries this id. Heal reads the Commitment from the OWN
    /// conductor and projects it.
    AbsentLocal,
    /// Present locally, but the peer advertises a DIFFERENT non-empty anchor.
    AnchorDivergent,
    /// Present locally with the SAME (or no peer-advertised) anchor, but the
    /// peer's non-empty `state` is strictly AHEAD of the local row's in the
    /// commitment lifecycle order — the row travelled and its standing did not,
    /// and the local row is the one that is behind.
    ///
    /// DIRECTION is load-bearing (2026-09-13). Until this date any inequality
    /// counted, so the peer holding the MORE ADVANCED standing and the peer
    /// holding the LESS advanced one both reported the same gap for the same
    /// row. The ahead peer then re-read its own conductor, got back the state it
    /// already held (`Refreshed`/`NoAdvance`), and cycled the id through the
    /// `MissLedger` forever — `divergent_actionable` plateaued at 25 fleet-wide
    /// against a quiesce ceiling of 2, with `state_divergent` nonzero on all
    /// seven peers. A gap this peer cannot act on is not this peer's gap: the
    /// BEHIND peer carries it, and heals it from its own conductor.
    ///
    /// An UNORDERED state string (either side outside
    /// [`crate::db::models::commitment_lifecycle_order`]) also lands here — an
    /// unknown vocabulary is never evidence of being ahead — and is named apart
    /// in the log by [`state_divergent_reason`].
    StateDivergent,
    /// Present locally and agreeing on every axis the peer offered evidence for.
    /// An EMPTY peer value is no evidence, never divergence — an un-anchored or
    /// pre-field peer must not manufacture a gap.
    InSync,
}

/// Pure diff for ONE advertised `(anchor, state)` against the local row.
///
/// `local` is `None` when no local row carries the id. Anchor divergence is
/// checked FIRST: an anchor move is the stronger evidence (the entry itself
/// changed) and a state change normally rides one, so reporting both for the
/// same row would double-count one divergence.
pub(crate) fn classify_rea_row_gap(
    local: Option<(&str, &str)>,
    peer_anchor: &str,
    peer_state: Option<&str>,
) -> ReaRowGap {
    let Some((local_anchor, local_state)) = local else {
        return ReaRowGap::AbsentLocal;
    };
    if !peer_anchor.is_empty() && local_anchor != peer_anchor {
        return ReaRowGap::AnchorDivergent;
    }
    match peer_state.map(str::trim).filter(|s| !s.is_empty()) {
        // DIRECTION, not difference: only a peer that is strictly AHEAD is
        // teaching this row something. See `StateAdvance`.
        Some(state) if state != local_state => match compare_rea_states(local_state, state) {
            StateAdvance::LocalAtOrAhead => ReaRowGap::InSync,
            StateAdvance::PeerAhead | StateAdvance::Unordered => ReaRowGap::StateDivergent,
        },
        _ => ReaRowGap::InSync,
    }
}

/// Which way a peer-advertised commitment state sits relative to the local row's,
/// in the lifecycle order of [`crate::db::models::commitment_lifecycle_order`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StateAdvance {
    /// The peer's state is strictly AHEAD. The local row is behind and can learn
    /// something by re-reading its own conductor — an actionable gap.
    PeerAhead,
    /// The local row is AT or AHEAD of the peer's state. Nothing to learn here:
    /// the lagging peer carries this gap itself and heals it from ITS own
    /// conductor. Not this peer's actionable gap.
    LocalAtOrAhead,
    /// At least one side is outside the known order. Conservative by
    /// construction — an unknown string is never evidence of being ahead, so it
    /// keeps the pre-2026-09-13 behaviour (counts as divergence) and is named
    /// apart in the log.
    Unordered,
}

/// Pure + total, so the direction rule is testable without a peer or a database.
pub(crate) fn compare_rea_states(local_state: &str, peer_state: &str) -> StateAdvance {
    use crate::db::models::commitment_lifecycle_order::rank;
    match (rank(local_state), rank(peer_state)) {
        (Some(local), Some(peer)) if peer > local => StateAdvance::PeerAhead,
        (Some(_), Some(_)) => StateAdvance::LocalAtOrAhead,
        _ => StateAdvance::Unordered,
    }
}

/// Log reason for a row [`classify_rea_row_gap`] already returned
/// [`ReaRowGap::StateDivergent`] for. Total (a `LocalAtOrAhead` pair never
/// reaches here) so the classifier and the log line cannot disagree.
pub(crate) fn state_divergent_reason(local_state: &str, peer_state: &str) -> &'static str {
    match compare_rea_states(local_state, peer_state) {
        StateAdvance::Unordered => "unordered-state",
        StateAdvance::PeerAhead | StateAdvance::LocalAtOrAhead => "peer-ahead",
    }
}

/// Discovery phase of the REA-commitment reconcile (steps 1–3): build the local
/// `(id → anchor)` inventory, ask every connected peer for its
/// `ProjectionInventory { rea_commitments }`, and diff into a per-sweep
/// [`GapTracker`] (an id missing locally, OR present with a different anchor, is a
/// gap). No conductor call happens here — [`heal_rea`] owns that.
async fn discover_rea(
    p2p: &dyn ReconcilePeers,
    pool: &DbPool,
    window: &mut InventoryWindow,
    misses: &mut MissLedger,
) -> ReaDiscovery {
    let app_ctx = crate::db::AppContext::default_lamad();
    // Rotating window offset for this sweep (advanced after the peer loop).
    let sweep_offset = window.offset_for(PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS);
    // Largest peer-reported corpus size this sweep — drives the wrap decision.
    let mut max_peer_total: u64 = 0;

    // (1) Local inventory: id → anchor (anchor "" when un-anchored).
    let (local_pairs, local_total) = {
        let mut conn = match pool.get() {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile: db conn failed; skipping sweep");
                return ReaDiscovery::empty();
            }
        };
        // Offset 0 / i64::MAX: the LOCAL diff needs the WHOLE local set (the
        // rotating window only bounds the PEER ask below).
        match crate::db::rea_commitments::inventory_for_reconcile(&mut conn, &app_ctx, 0, i64::MAX)
        {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile: local inventory failed; skipping sweep");
                return ReaDiscovery::empty();
            }
        }
    };
    // id → (anchor, state). The state half is what makes a travelled-but-frozen
    // row visible; see [`ReaRowGap`].
    let local_rows: std::collections::HashMap<String, (String, String)> = local_pairs
        .iter()
        .map(|(id, anchor, state)| (id.clone(), (anchor.clone(), state.clone())))
        .collect();

    // (2) Ask connected peers for their inventory. Collect all peer entries
    // first (one pass), THEN build the tracker — so anchor-divergent ids (present
    // locally but with a different anchor) can be excluded from the tracker's
    // local set and thus admitted as gaps by `discover()`. This keeps ONE
    // tracker on the shared rails without reaching into its internals.
    let peers = p2p.list_peers().await;
    let mut peers_asked = 0usize;
    let mut ids_discovered = 0usize;
    let mut divergent_anchor = 0usize;
    let mut divergent_state = 0usize;
    // The union of ids any peer advertised, with the FIRST peer that did so
    // (for the heal WARN log). Anchor-divergent ids are recorded the same way.
    let mut discovered_by: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    // Ids present locally that disagree with a peer on EITHER compared axis
    // (anchor or lifecycle state) — excluded from the tracker's local set so
    // they heal. One set: both axes produce the same cure.
    let mut divergent_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    // id → first NON-EMPTY advertised anchor. The cross-sweep [`MissLedger`]
    // keys its retry budget on this: a peer advertising a DIFFERENT anchor is
    // new evidence and re-admits an exhausted id.
    let mut advertised_anchor: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    // id → first NON-EMPTY advertised lifecycle state. Composed into the
    // [`MissLedger`] evidence key beside the anchor, so a peer that GRADUATES a
    // commitment (same anchor, new state) counts as new evidence and re-admits
    // an id whose budget was spent. Without this a row wrong on state alone
    // would exhaust once and never be re-asked — the "already-wrong rows never
    // re-heal" half of the 2026-09-12c custody-standing red.
    let mut advertised_state: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    for peer in &peers {
        let request = ViewFederationRequest {
            view_kind: ViewKind::ProjectionInventory {
                filter: None,
                table: PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS.to_string(),
            },
            // Carries the local agent; the responder ignores ownership for
            // ProjectionInventory (it returns what IT holds, not an agent view).
            agent_cid: p2p.agent_pubkey().to_string(),
            request_id: uuid::Uuid::new_v4().to_string(),
            // Rotating window: this sweep asks for the page at `sweep_offset` so
            // successive sweeps cover a corpus larger than the responder's cap.
            inventory_offset: Some(sweep_offset),
            head_corpus_digest: None,
        };
        // Q11 atomic timing budget: the inventory-page RPC itself, per peer
        // per table — timed regardless of outcome (a timeout is a real cost).
        let inventory_page_started = std::time::Instant::now();
        let call_result = p2p
            .view_federate(&peer.peer_id, request, PEER_TIMEOUT)
            .await;
        crate::metrics::observe_atom_duration(
            crate::metrics::ConvergenceAtom::InventoryPage,
            inventory_page_started.elapsed(),
        );
        let resp = match call_result {
            Ok(r) => r,
            Err(_) => continue, // peer offline/timeout — discovery is best-effort
        };
        peers_asked += 1;

        let payload: ProjectionInventoryPayload =
            match serde_json::from_value(resp.slice.payload.0.clone()) {
                Ok(p) => p,
                Err(e) => {
                    // WARN, not debug: an undecodable inventory is a protocol
                    // break (version skew), and at debug it is invisible in
                    // Loki — the 2026-06-10 Phase-0 read could not tell
                    // "peers advertise nothing" from "responses don't decode".
                    tracing::warn!(
                        target: "elohim_storage::projection_reconcile",
                        peer = %peer.peer_id,
                        error = %e,
                        "projection-reconcile: peer inventory payload undecodable; skipping peer"
                    );
                    continue;
                }
            };

        // Track the largest corpus any peer reports so the window knows when it
        // has covered the whole table and should wrap. Honesty (Fix 2c): when
        // `total > entries.len()` the peer's inventory is WINDOWED — ids outside
        // this page are unknown-this-sweep, NOT absent. This arm only classifies
        // ADVERTISED ids (see below), so it never concludes absence/in-sync about
        // a non-advertised id; the rotating window guarantees eventual coverage.
        max_peer_total = max_peer_total.max(payload.total as u64);
        // Offset-aware: rows remain BEYOND this page only when
        // offset + served < total. Without the offset term the FINAL page of a
        // rotating window (which reaches the corpus end) would false-log
        // "windowed" merely because served < total.
        let windowed =
            (sweep_offset as usize).saturating_add(payload.entries.len()) < payload.total;

        // Per-peer INFO: makes the discovery leg observable end-to-end
        // (which peers answered, and with how much, and whether truncated).
        tracing::info!(
            target: "elohim_storage::projection_reconcile",
            peer = %peer.peer_id,
            entries = payload.entries.len(),
            peer_total = payload.total,
            offset = sweep_offset,
            windowed = windowed,
            "projection-reconcile: peer inventory received"
        );

        ids_discovered += payload.entries.len();
        for entry in &payload.entries {
            discovered_by
                .entry(entry.id.clone())
                .or_insert_with(|| peer.peer_id.clone());
            if !entry.dht_anchor_hash.is_empty() {
                advertised_anchor
                    .entry(entry.id.clone())
                    .or_insert_with(|| entry.dht_anchor_hash.clone());
            }
            if let Some(state) = entry
                .commitment_state
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                advertised_state
                    .entry(entry.id.clone())
                    .or_insert_with(|| state.to_string());
            }
            // Divergence on either compared axis. An empty remote value is not
            // evidence (the peer is itself un-anchored / pre-field), and an id
            // already recorded divergent is never counted twice.
            if let Some((local_anchor, local_state)) = local_rows.get(&entry.id) {
                match classify_rea_row_gap(
                    Some((local_anchor.as_str(), local_state.as_str())),
                    &entry.dht_anchor_hash,
                    entry.commitment_state.as_deref(),
                ) {
                    ReaRowGap::AnchorDivergent => {
                        if divergent_ids.insert(entry.id.clone()) {
                            divergent_anchor += 1;
                        }
                    }
                    ReaRowGap::StateDivergent => {
                        if divergent_ids.insert(entry.id.clone()) {
                            divergent_state += 1;
                            let advertised = entry
                                .commitment_state
                                .as_deref()
                                .map(str::trim)
                                .unwrap_or("");
                            tracing::warn!(
                                target: "elohim_storage::projection_reconcile",
                                commitment_id = %entry.id,
                                peer = %peer.peer_id,
                                local_state = %local_state,
                                peer_state = %advertised,
                                // `peer-ahead` (the local row is behind and can
                                // learn) vs `unordered-state` (a vocabulary
                                // outside `commitment_lifecycle_order`, counted
                                // conservatively). A rising `unordered-state`
                                // share means the substrate grew a state this
                                // order does not know yet.
                                reason = %state_divergent_reason(local_state, advertised),
                                "projection-reconcile: STATE-DIVERGENT commitment — the row \
                                 converged but its standing did not; re-reading from the own \
                                 conductor"
                            );
                        }
                    }
                    ReaRowGap::InSync | ReaRowGap::AbsentLocal => {}
                }
            }
        }
    }

    // Advance the rotating window for the next sweep (wraps at the largest total).
    window.advance(
        PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS,
        sweep_offset,
        max_peer_total,
    );
    // Window-progress companions: THIS sweep's requested offset and the
    // clamped corpus size it saw, so a sample reads as "1052 actionable at
    // offset 2000 of 4440" instead of a bare number with no denominator.
    // Gated on the SAME measured precondition as the value gauges (F4/F9):
    // `peers_asked == 0` means no peer actually reported a corpus size this
    // sweep, so publishing `window_total` would write the false 0 A1 exists
    // to outlaw on the value gauges — leave the prior sample standing.
    if peers_asked > 0 {
        crate::metrics::set_projection_reconcile_window_gauges(
            "rea",
            u64::from(sweep_offset),
            max_peer_total.min(MAX_INVENTORY_WINDOW_TOTAL),
        );
    }

    // Build the tracker: local set EXCLUDES anchor-divergent ids so `discover()`
    // admits them alongside genuinely-absent ids. All discovered ids flow
    // through the one gap state machine (absence + divergence, unified).
    let tracker_local: std::collections::HashSet<String> = local_rows
        .keys()
        .filter(|id| !divergent_ids.contains(*id))
        .cloned()
        .collect();
    let mut tracker = GapTracker::new(MAX_RETRIES);
    tracker.set_local_ids(tracker_local.clone());
    // Cross-sweep retry budget: an id the conductor has failed to resolve for
    // MAX_RETRIES sweeps under UNCHANGED peer evidence stops being re-asked
    // (the ~151k-missing-outcomes treadmill). Ids already held locally are
    // forgotten, so a later relapse starts from a clean budget.
    let mut exhausted_persistent = 0usize;
    // The DIVERGENT share of the exhaustion — the discovery-side half of this
    // arm's adjudication (mirrors the content arm's `exhausted_divergent`). An
    // exhausted id is held back from the tracker, so the heal leg can never see
    // it again; counting it as unresolved divergence every sweep forever is what
    // pinned `converged` at 0 with a static residue.
    let mut exhausted_divergent = 0usize;
    // Divergent ids on their LAST granted retry this sweep — see
    // [`ReaDiscovery::exhausting_divergent`].
    let mut exhausting_divergent: std::collections::HashMap<String, u32> =
        std::collections::HashMap::new();
    let mut admitted: Vec<String> = Vec::new();
    // Heal-leg evidence for every ADMITTED id — see [`ReaDiscovery::heal_evidence`].
    let mut heal_evidence: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for id in discovered_by.keys() {
        if tracker_local.contains(id) {
            misses.resolved(PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS, id);
            continue;
        }
        // Evidence spans BOTH compared axes (see `advertised_state`): a
        // graduation that leaves the anchor untouched must still read as new
        // evidence, or a state-divergent row exhausts once and is never
        // re-asked.
        let evidence = format!(
            "{}|{}",
            advertised_anchor.get(id).map(String::as_str).unwrap_or(""),
            advertised_state.get(id).map(String::as_str).unwrap_or(""),
        );
        match misses.admit(
            PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS,
            id,
            &evidence,
            divergent_ids.contains(id),
        ) {
            Admission::Retry => {
                // Last granted attempt AND divergent: if the own conductor
                // answers nothing this time, the heal leg may adjudicate rather
                // than mark it failed against a budget that is already gone.
                if divergent_ids.contains(id)
                    && misses.budget_spent(PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS, id)
                {
                    // Carry the reads THIS round granted (1 on a re-admission,
                    // MAX_RETRIES on a fresh claim) so the adjudication line
                    // reports what was actually spent.
                    exhausting_divergent.insert(
                        id.clone(),
                        misses.granted_reads(PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS, id),
                    );
                }
                // The heal-leg key composes the MissLedger's peer-advertised
                // evidence with the LOCAL row's own standing, so a local write
                // (HTTP update, commitment-signal worker, an earlier heal)
                // re-admits the id just as a changed advertisement does. An
                // absent-local id contributes two empty halves, which is itself
                // evidence — the moment the row lands, the key changes.
                let (local_anchor, local_state) = local_rows
                    .get(id)
                    .map(|(a, s)| (a.as_str(), s.as_str()))
                    .unwrap_or(("", ""));
                heal_evidence.insert(
                    id.clone(),
                    format!("{evidence}|{local_anchor}|{local_state}"),
                );
                admitted.push(id.clone());
            }
            Admission::Exhausted => {
                exhausted_persistent += 1;
                if divergent_ids.contains(id) {
                    exhausted_divergent += 1;
                }
            }
        }
    }
    tracker.discover(admitted);

    ReaDiscovery {
        tracker,
        discovered_by,
        divergent_ids,
        peers_asked,
        ids_discovered,
        divergent_anchor,
        divergent_state,
        exhausting_divergent,
        heal_evidence,
        divergent_refused: exhausted_divergent,
        exhausted_persistent,
        local_total,
        // MEASURED means OBSERVED, not merely "no error was thrown": a sweep
        // where every `view_federate` call errored (peer partition) reaches
        // here with `peers_asked == 0` and all-zero counts indistinguishable
        // from a healthy in-sync arm — the N2 false-green this bit exists to
        // stop. `true` here left a peer-partition sweep publishing gauges
        // (and the A1/A1b measured bit) as if it had actually measured.
        measured: peers_asked > 0,
        // Filled in by `run_discovery` once every arm has run — the ledger is
        // shared across arms, so draining it here would race the others.
        miss_facts: MissLedgerFacts::default(),
    }
}

/// Heal phase of the REA-commitment reconcile (step 4): for each discovered gap,
/// read the OWN conductor's `get_rea_commitment(id)` and upsert through the shared
/// mapping (`mark_completed`), or `mark_failed` (retried next sweep) when the
/// conductor can't see it. Runs only once the lamad bridge is up; may span many
/// discovery ticks on a saturated conductor, so it is scheduled single-flight OFF
/// the discovery ticker (see `main.rs`). A heal logs WARN naming the id and the
/// peer that discovered it (a visible mutual-aid event).
/// The admission class the REA heal leg's `get_rea_commitment` read takes — the
/// REA sibling of [`crate::services::head_adoption`]'s `SWEEP_PROBE_CLASS`, and
/// for the same reason.
///
/// Named rather than inlined because the default is the wrong one and silently
/// so: plain
/// [`crate::services::conductor_writes::get_rea_commitment`] takes
/// [`crate::services::conductor_writes::REA_COMMITMENT_READ_DEFAULT_CLASS`]
/// (Interactive, correct for the HTTP handler in `api::rea_commitments`), so a
/// sweep read written the obvious way puts reconciler load in the lane a
/// person's commitment read is standing in. Measured 2026-09-20 on a SETTLED
/// household mesh: this one function was ~80% of every conductor call the node
/// made, 80-120/min, all Interactive, with nobody waiting on any of them.
///
/// **Contract test:** [`tests::the_rea_heal_commitment_read_is_background_classed`].
const REA_HEAL_PROBE_CLASS: crate::conductor_admission::AdmissionClass =
    crate::conductor_admission::AdmissionClass::Background;

/// The evidence this sweep enqueued `id` on, as the settled-verdict ledger keys
/// it. `""` when discovery carried none — itself a distinct key, so an id that
/// later gains evidence re-admits.
fn rea_heal_evidence_for(
    heal_evidence: &std::collections::HashMap<String, String>,
    id: &str,
) -> String {
    heal_evidence.get(id).cloned().unwrap_or_default()
}

/// Split this sweep's REA gap ids into the ones that must cost a
/// `get_rea_commitment` round-trip and the ones whose ADJUDICATED verdict is
/// already known against unchanged evidence.
///
/// Extracted pure so the whole lever is testable without a conductor: `heal_rea`
/// takes an `Arc<HcClient>` and there is no mocking seam in front of it, so the
/// assertion "a second sweep issues ZERO conductor reads for this id" is made
/// HERE, against the exact function the leg calls — a re-read happens iff the id
/// lands in the first returned vector.
fn partition_rea_gap_ids(
    gap_ids: Vec<String>,
    divergent_ids: &std::collections::HashSet<String>,
    heal_evidence: &std::collections::HashMap<String, String>,
    window: std::time::Duration,
) -> (Vec<String>, Vec<(String, crate::metrics::ReaHealSkip)>) {
    let mut to_read = Vec::new();
    let mut remembered = Vec::new();
    for id in gap_ids {
        let evidence = rea_heal_evidence_for(heal_evidence, &id);
        match crate::services::rea_verdict_backoff::remembered(&id, &evidence, window) {
            Some(verdict) => remembered.push((id, verdict)),
            None => to_read.push(id),
        }
    }
    // A recent lifecycle change must reach the own-conductor verification
    // before old missing records can consume this leg's wall-clock budget.
    // Stable ordering keeps every candidate and preserves each class's queue
    // order; it grants no authority and changes neither retries nor pacing.
    to_read.sort_by_key(|id| !divergent_ids.contains(id));
    (to_read, remembered)
}

/// Book every REPLAYED refusal exactly as the arm that would have been reached
/// books it, and return its contribution to `divergent_refused`.
///
/// This is the HONESTY seam. Both replayed verdicts are arms that
/// `mark_completed` the id and add 1 to `divergent_refused` — so a skip must do
/// precisely that and nothing else. Getting this wrong in either direction is a
/// gauge forgery: omitting `mark_completed` would leave an adjudicated gap
/// `pending` and pin `caughtUp` false forever, and omitting the
/// `divergent_refused` increment would make the node look LESS converged than
/// re-reading would have, since `divergent_refused` is subtracted from the
/// divergence the `converged` term is computed against
/// (`set_projection_reconcile_divergent_refused`, re-published from `run_heal`
/// after this leg returns).
///
/// The per-id log stays at `debug!`: this is by definition the repeat the leg
/// has already reported at least once, and the identical WARN/INFO firing 124×
/// per 10 minutes is a large part of why the treadmill hid in plain sight. The
/// per-sweep roll-up line at the end of `heal_rea` carries the count.
fn apply_remembered_rea_refusals(
    remembered: &[(String, crate::metrics::ReaHealSkip)],
    tracker: &mut GapTracker,
) -> usize {
    for (id, verdict) in remembered {
        tracker.mark_completed(id);
        crate::metrics::inc_rea_heal_refused_skipped(*verdict);
        crate::metrics::inc_projection_heal_outcome(
            "rea",
            HealOutcomeKind::RefusedDeferred.label(),
        );
        tracing::debug!(
            target: "elohim_storage::projection_reconcile",
            commitment_id = %id,
            verdict = %{
                use seam_contracts::ReasonLabel as _;
                verdict.label()
            },
            "projection-reconcile[rea]: replayed an adjudicated refusal — the evidence that \
             produced it is unchanged, so the own conductor was not re-read"
        );
    }
    remembered.len()
}

/// What the REA heal leg knows BEFORE it touches the conductor — everything
/// [`discover_rea`] learned, plus the cross-sweep ledger facts only
/// [`run_discovery`] can drain. Grouped because they are produced by one pass
/// and travel together; the heal leg reads them and never writes them.
struct ReaHealContext<'a> {
    discovered_by: &'a std::collections::HashMap<String, String>,
    divergent_ids: &'a std::collections::HashSet<String>,
    exhausting_divergent: &'a std::collections::HashMap<String, u32>,
    heal_evidence: &'a std::collections::HashMap<String, String>,
    miss_facts: &'a MissLedgerFacts,
}

async fn heal_rea(
    tracker: &mut GapTracker,
    ctx: ReaHealContext<'_>,
    hc: &Arc<HcClient>,
    pool: &DbPool,
    pacing: &HealPacing,
    receipts: &ReadReceipts,
) -> ReaHealOutcome {
    let ReaHealContext {
        discovered_by,
        divergent_ids,
        exhausting_divergent,
        heal_evidence,
        miss_facts,
    } = ctx;
    let app_ctx = crate::db::AppContext::default_lamad();
    // Heal-side half of this arm's divergence adjudication (see
    // [`ReaDiscovery::divergent_refused`] for the discovery-side half).
    let mut divergent_refused = 0usize;

    // (3+4) Heal each gap from the OWN conductor, bounded by the REA leg budget.
    // REA runs FIRST (in `run_heal`) with its own reserved budget, so a small REA
    // backlog is never starved behind the large content queue (the incident).
    let leg_start = std::time::Instant::now();
    // SETTLED-VERDICT REPLAY. An id whose adjudicated refusal is already known
    // against UNCHANGED evidence is booked from memory rather than re-derived
    // from the own conductor — identical effect on the tracker, on
    // `divergent_refused` and on every gauge; only the round-trip is elided.
    // NOT an exclusion and NOT a terminality claim: see
    // `services::rea_verdict_backoff` for the four automated exits.
    let replay_window = crate::config::heal_missing_backoff_window();
    let (gap_ids, remembered) = partition_rea_gap_ids(
        tracker.pending_ids(),
        divergent_ids,
        heal_evidence,
        replay_window,
    );
    divergent_refused += apply_remembered_rea_refusals(&remembered, tracker);
    // The deliberate exception: a replayed verdict consumes an owed
    // re-admission read (see [`ReadReceipts`]).
    for (id, _) in &remembered {
        receipts.replayed(PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS, id);
    }
    let to_read_total = gap_ids.len();
    let prioritized_divergent = gap_ids
        .iter()
        .filter(|id| divergent_ids.contains(*id))
        .count();
    let mut attempted_records = 0usize;
    let mut circuit = HealCircuit::new(pacing.circuit_timeout_threshold);
    for id in gap_ids {
        attempted_records += 1;
        let evidence = rea_heal_evidence_for(heal_evidence, &id);
        let attempt = call_with_retry(pacing, || {
            crate::services::conductor_writes::get_rea_commitment_classed(
                hc,
                &id,
                REA_HEAL_PROBE_CLASS,
            )
        })
        .await;
        // The read completed — receipted unless it was a local refusal.
        receipt_read(
            receipts,
            PROJECTION_INVENTORY_TABLE_REA_COMMITMENTS,
            &id,
            &attempt.result,
        );
        circuit.record(&attempt.result);
        let kind = match attempt.result {
            Ok(Some(output)) => match heal_one(&output, pool, &app_ctx, hc).await {
                Ok(ReaHealWrite::Wrote(ReaAnchorWrite::Advanced)) => {
                    tracker.mark_completed(&id);
                    // The row MOVED, so any remembered refusal for it is now
                    // false. The advance also changes the LOCAL half of the
                    // evidence key (which re-admits it anyway) — this is the
                    // belt-and-braces half, keeping "a ledger entry never
                    // outlives the row state it describes" true by construction.
                    crate::services::rea_verdict_backoff::note_progress(&id);
                    let peer = discovered_by
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| "unknown".to_string());
                    tracing::warn!(
                        target: "elohim_storage::projection_reconcile",
                        commitment_id = %id,
                        discovered_via_peer = %peer,
                        retried = attempt.retried,
                        "projection-reconcile: HEALED rea_commitment from own conductor (peer discovery)"
                    );
                    if attempt.retried {
                        HealOutcomeKind::TimeoutRetried
                    } else {
                        HealOutcomeKind::Healed
                    }
                }
                Ok(ReaHealWrite::RefusedConductorBehind) => {
                    // The own conductor's view of this commitment is BEHIND the
                    // local row's standing — it answered with a state that would
                    // walk a settled obligation back into a live one. The row is
                    // left untouched and the gap is ADJUDICATED for the same
                    // reason `Refreshed` is: re-reading this conductor cannot
                    // resolve it, so counting it actionable every sweep forever
                    // would pin `converged` at 0 against a residue heal is right
                    // to refuse.
                    //
                    // WARN, not INFO: a conductor lagging the projection it is
                    // supposed to be the truth for is a real substrate fact
                    // someone should see, not routine refusal bookkeeping.
                    tracker.mark_completed(&id);
                    divergent_refused += 1;
                    // Remember the adjudication against the evidence that
                    // produced it, so the next sweep does not re-derive it while
                    // nothing has changed. A REPEAT (same verdict, same
                    // evidence, window merely lapsed) drops to `debug!`: the
                    // first occurrence is the substrate fact worth seeing, the
                    // 124th in ten minutes is the noise that hid it.
                    let repeat = crate::services::rea_verdict_backoff::note_settled(
                        &id,
                        &evidence,
                        crate::metrics::ReaHealSkip::ConductorBehind,
                    );
                    if repeat {
                        tracing::debug!(
                            target: "elohim_storage::projection_reconcile",
                            commitment_id = %id,
                            reason = "conductor-behind",
                            "projection-reconcile[rea]: own conductor still answers from BEHIND this row's standing — refused again against unchanged evidence"
                        );
                    } else {
                        tracing::warn!(
                            target: "elohim_storage::projection_reconcile",
                            commitment_id = %id,
                            reason = "conductor-behind",
                            "projection-reconcile[rea]: own conductor answered from BEHIND this row's standing — refused, row left untouched (a heal may advance standing, never regress it)"
                        );
                    }
                    HealOutcomeKind::ConductorBehind
                }
                Ok(ReaHealWrite::Wrote(ReaAnchorWrite::NoAdvance)) => {
                    // No newer AUTHORITY was applied: the own conductor answered
                    // with the action this row already anchors, or with a
                    // strictly older signed version of the same lineage. Nothing
                    // moved, so the peer-advertised divergence that enqueued this
                    // row is UNCHANGED. Deliberately NOT logged as HEALED (the
                    // `Refreshed` discipline the content arm established) and
                    // ADJUDICATED: heal has done everything it can here, and only
                    // a canonical channel can converge the two roots. Counting it
                    // as unresolved divergence every sweep forever is what held
                    // the fleet's `converged` gauge at 0 against a static residue.
                    tracker.mark_completed(&id);
                    divergent_refused += 1;
                    // Same discipline as the `RefusedConductorBehind` arm above:
                    // remember the adjudication against its evidence, and demote
                    // an unchanged re-adjudication to `debug!`. This is the arm
                    // that produced the 80-120 calls/min at rest.
                    let repeat = crate::services::rea_verdict_backoff::note_settled(
                        &id,
                        &evidence,
                        crate::metrics::ReaHealSkip::NoAdvance,
                    );
                    if repeat {
                        tracing::debug!(
                            target: "elohim_storage::projection_reconcile",
                            commitment_id = %id,
                            "projection-reconcile[rea]: still no newer authority — same verdict against unchanged evidence (only a canonical channel can converge these roots)"
                        );
                    } else {
                        tracing::info!(
                            target: "elohim_storage::projection_reconcile",
                            commitment_id = %id,
                            "projection-reconcile[rea]: no newer authority applied — divergence NOT resolved (own conductor answered the version this row already holds)"
                        );
                    }
                    HealOutcomeKind::Refreshed
                }
                Ok(ReaHealWrite::DeferredRace) => {
                    // Another writer (the commitment-signal worker, an HTTP
                    // update) moved this row between the authority read and the
                    // CAS. Leave it PENDING and spend no retry: the tracker is
                    // per-sweep, so the next sweep re-attempts it fresh against
                    // whatever the winner wrote. `Unattempted` exists for exactly
                    // this — not an error, not progress.
                    tracing::debug!(
                        target: "elohim_storage::projection_reconcile",
                        commitment_id = %id,
                        "projection-reconcile[rea]: row moved under the authority read — re-attempted next sweep, no retry spent"
                    );
                    HealOutcomeKind::Unattempted
                }
                Err(e) => {
                    tracing::warn!(commitment_id = %id, error = %e, "projection-reconcile: authenticated lifecycle application failed; retry next sweep");
                    tracker.mark_failed(&id);
                    HealOutcomeKind::Failed
                }
            },
            Ok(None) if exhausting_divergent.contains_key(&id) => {
                // The own conductor cannot see a commitment this projection
                // HOLDS, and the cross-sweep retry budget for this claim is now
                // spent: next sweep the `MissLedger` stops admitting the id
                // altogether, so `mark_failed` here would spend a retry that no
                // longer exists and leave the gap counted as actionable against a
                // peer this node cannot reach through its own conductor.
                //
                // Adjudicate instead. The gap does not disappear — it stays in
                // the divergence TOTAL and on `known_divergent` — it stops being
                // claimed as something THIS peer can act on. Only the peer whose
                // conductor holds the entry can converge it.
                tracker.mark_completed(&id);
                divergent_refused += 1;
                let peer = discovered_by
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| "unknown".to_string());
                tracing::warn!(
                    target: "elohim_storage::projection_reconcile",
                    commitment_id = %id,
                    discovered_via_peer = %peer,
                    reads_granted = exhausting_divergent.get(&id).copied().unwrap_or(MAX_RETRIES),
                    "projection-reconcile[rea]: own conductor cannot see this divergent \
                     commitment after every read its admission round granted — ADJUDICATED, not actionable by \
                     this peer (only the peer whose conductor holds the entry can converge it)"
                );
                HealOutcomeKind::MissingRefused
            }
            Ok(None) => {
                // Conductor can't see it — retry on NEXT sweep, never immediate.
                // A plain absent-local miss stays on the `failed` term; the
                // ledger bounds it by ceasing to admit the id after MAX_RETRIES.
                tracing::debug!(commitment_id = %id, "projection-reconcile: own conductor returned None; retry next sweep");
                tracker.mark_failed(&id);
                HealOutcomeKind::Missing
            }
            Err(e) => {
                // NOT adjudicated, deliberately — including on an exhausted
                // budget. A timeout is an UNREACHABLE conductor, which is LOAD,
                // and load is exactly what the fleet-quiesce gate exists to see.
                // Adjudicating `timeout_exhausted` would turn a saturated node
                // into a converged one on paper.
                let transient = is_transient_conductor_error(&e);
                tracing::warn!(commitment_id = %id, error = %e, transient, "projection-reconcile: conductor get failed; retry next sweep");
                tracker.mark_failed(&id);
                if transient {
                    HealOutcomeKind::TimeoutExhausted
                } else {
                    HealOutcomeKind::Failed
                }
            }
        };
        crate::metrics::inc_projection_heal_outcome("rea", kind.label());

        // Per-leg budget: yield the single-flight guard so the leg recycles next
        // sweep. Un-attempted rows are re-discovered (the tracker is per-sweep), so
        // nothing is lost — the next leg re-attempts them fresh.
        if leg_start.elapsed() >= pacing.rea_leg_budget {
            tracing::info!(
                target: "elohim_storage::projection_reconcile",
                budget_secs = pacing.rea_leg_budget.as_secs(),
                "projection-reconcile: rea heal hit leg budget — yielding, remaining gaps resume next sweep"
            );
            break;
        }

        // Unresponsive-conductor circuit: shed the rest of the leg rather than
        // stack more abandoned-but-still-executing calls on it (see `HealCircuit`).
        if circuit.is_open() {
            tracing::warn!(
                target: "elohim_storage::projection_reconcile",
                consecutive_timeouts = circuit.consecutive_timeouts(),
                "projection-reconcile: rea heal OPENED the unresponsive-conductor circuit — shedding the rest of the leg, remaining gaps resume next sweep"
            );
            break;
        }
    }

    // SETTLED-VERDICT LEDGER LINE — the per-sweep roll-up that replaces the
    // per-id repeat chatter. `to_read` vs `replayed` is the split that makes the
    // lever checkable rather than asserted: `replayed` RISING while the
    // `refreshed` / `conductor_behind` outcome series FALL is the reclaimed
    // round-trips, and `divergent_refused` staying put across the change is the
    // proof the adjudication itself is unaltered.
    tracing::info!(
        target: "elohim_storage::projection_reconcile",
        to_read = to_read_total,
        prioritized_divergent,
        attempted_records,
        replayed = remembered.len(),
        divergent_refused,
        replay_window_secs = replay_window.as_secs(),
        verdict_ledger_tracked = crate::services::rea_verdict_backoff::tracked(),
        miss_dormant = miss_facts.dormant,
        miss_readmitted = miss_facts.readmitted,
        miss_longest_dormancy_secs = miss_facts.longest_dormancy.as_secs(),
        "projection-reconcile[rea]: heal leg finished (to_read = eligible ids queued for \
         own-conductor reads; attempted_records = ids actually read before the leg yielded; \
         prioritized_divergent = queued held-row changes scheduled first; \
         replayed = ids whose adjudicated refusal \
         was reused against unchanged evidence, adjudicated identically and still counted as \
         divergence; miss_dormant = ids the cross-sweep ledger is holding back on its \
         wall-clock dormancy ladder, miss_readmitted = ids whose dormancy lapsed this sweep \
         and were asked again, miss_longest_dormancy_secs = how long the most patient one has \
         been held — the arm that used to be silent)"
    );

    tracker.update_caught_up();
    ReaHealOutcome {
        counts: tracker.counts(),
        divergent_refused,
    }
}

/// Heal-side output for the REA arm. Mirrors [`ContentHealOutcome`].
struct ReaHealOutcome {
    counts: crate::p2p::reconcile_rails::GapCounts,
    /// Divergent rows the own conductor ADJUDICATED this sweep — either by
    /// answering with no newer authority than the local row already holds
    /// ([`ReaAnchorWrite::NoAdvance`]) or by answering from BEHIND the local
    /// row's standing ([`ReaHealWrite::RefusedConductorBehind`]). The heal-side
    /// half of this arm's `divergent_refused`, added to
    /// [`ReaDiscovery::divergent_refused`] before `publish_sweep`.
    ///
    /// Disjoint from the discovery-side half by construction: an id the
    /// [`MissLedger`] exhausted is never admitted to the tracker, so it can never
    /// reach this leg and be double-counted.
    divergent_refused: usize,
}

/// Did VERIFIED NEWER authority move this row, or did an identical/older
/// observation leave it unchanged? The REA analog of the content arm's
/// [`crate::db::content_diesel::StampOutcome`] split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReaAnchorWrite {
    /// A verified newer observation was applied atomically — the row was absent,
    /// or the answered action is a strictly later signed version of the lineage
    /// this row already holds. Real convergence.
    Advanced,
    /// An identical or strictly older verified observation left the row
    /// unchanged, so the peer-advertised divergence that enqueued this row is
    /// UNCHANGED and will re-enqueue next sweep. Not progress, and not a defect:
    /// this peer and its peers hold genuinely different roots and no amount of
    /// own-conductor healing can converge them.
    NoAdvance,
}

/// What one heal attempt DID to the local row — which now includes the case
/// where it correctly did NOTHING.
///
/// [`ReaAnchorWrite`] answers "did verified newer authority land"; this answers
/// the question that comes BEFORE it: was the own conductor's answer allowed to
/// be written at all. Composed rather than merged so the authority classifier
/// keeps its pure, single-axis meaning (and its tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReaHealWrite {
    /// The answer was written; the inner value says whether authority advanced.
    Wrote(ReaAnchorWrite),
    /// REFUSED: the own conductor answered from BEHIND the local row's standing,
    /// so writing it would have REGRESSED a settled commitment back into a live
    /// one. The row is left exactly as it stands and the gap is adjudicated.
    ///
    /// The live shape (household, 2026-09-13, a2o `A doorway never forwards a
    /// forwarded request`): a `project-epr` hosting contract is cancelled
    /// through the doorway's admin path, the local row settles to `cancelled`,
    /// alpha's own dispatch correctly 404s — and ~40s later the row is `active`
    /// again, the `ProjectionSignal` re-installs the route, and the visitor gets
    /// a 200 from a contract nobody holds.
    RefusedConductorBehind,
    /// Another writer moved the row between this leg's authority read and its
    /// compare-and-swap. Not an error and not progress: the id is left PENDING
    /// so the next sweep re-attempts it fresh, and — critically — no
    /// [`MissLedger`] retry is spent. The commitment-signal worker writes the
    /// same rows this sweep does, so a lost race is ROUTINE; charging it to the
    /// retry budget would exhaust ids that nothing is actually wrong with.
    DeferredRace,
}

/// Authenticate the exact returned action through the SHARED lifecycle path,
/// then apply it under the projection's compare-and-swap.
///
/// The answered action is a HINT, never the write:
/// [`crate::services::rea_commitment_record::observe`] loads the exact record
/// for that action from the own conductor, verifies its signature and entry
/// definition, walks its signed `Update` lineage back to the root, and refuses
/// anything that is not a strictly later signed version of the lineage this row
/// already anchors. An identical or older observation returns
/// [`ReaAnchorWrite::NoAdvance`] and touches nothing.
///
/// The `answered < local` STANDING guard that 493adaabb put in front of the
/// upsert now lives at the actual write site
/// ([`crate::db::rea_commitment_lifecycle::would_regress_state`], enforced
/// inside [`crate::db::rea_commitment_lifecycle::apply`]'s transaction), so it
/// covers EVERY projection path — signal, HTTP create/update, refresh and this
/// heal — rather than the heal leg alone. It surfaces here unchanged, as
/// [`ReaHealWrite::RefusedConductorBehind`].
async fn heal_one(
    output: &shefa_types::ReaCommitmentOutput,
    pool: &DbPool,
    app_ctx: &crate::db::AppContext,
    hc: &Arc<HcClient>,
) -> Result<ReaHealWrite, crate::error::StorageError> {
    use crate::db::rea_commitment_lifecycle::ApplyOutcome;
    match crate::services::rea_commitment_projection::project(
        hc,
        pool,
        app_ctx,
        &output.commitment.id,
        &output.action_hash.to_string(),
    )
    .await?
    {
        ApplyOutcome::Advanced => Ok(ReaHealWrite::Wrote(ReaAnchorWrite::Advanced)),
        ApplyOutcome::Unchanged => Ok(ReaHealWrite::Wrote(ReaAnchorWrite::NoAdvance)),
        ApplyOutcome::RefusedConductorBehind => Ok(ReaHealWrite::RefusedConductorBehind),
        ApplyOutcome::Deferred => Ok(ReaHealWrite::DeferredRace),
    }
}

// ============================================================================
// Content-anchor reconcile arm (notary-authority Leg 4)
// ============================================================================

/// Discovery-side output for the content arm (notary-authority Leg 4): the gap
/// set (as a per-sweep [`GapTracker`]) + observability numbers, carried to the
/// heal leg. Mirrors [`ReaDiscovery`]. Only `divergent_anchor` folds into the
/// shared [`ProjectionReconcileStatus`] (the one cross-arm counter the status
/// surface carries); the rest is log-observable — extending the ts-rs-exported
/// status struct with content fields would change the `p2p-status` wire shape
/// (owned elsewhere).
pub struct ContentDiscovery {
    tracker: GapTracker,
    discovered_by: std::collections::HashMap<String, String>,
    divergent_anchor: usize,
    /// The ADJUDICATED share of `divergent_anchor` — divergence this sweep is
    /// not permitted (or no longer able) to resolve, and which therefore must not
    /// defeat convergence:
    ///
    /// - **refused-declared** — the local row already carries a DIFFERENT
    ///   declared head, so heal is FORBIDDEN to move it (`StampMode::GapFill` →
    ///   [`crate::db::content_diesel::StampOutcome::SkippedDeclared`]); only a
    ///   canonical channel may. This is the DOMINANT class on a live peer
    ///   (matthew: 6071 refusals against 8 heals in 12h), and gating convergence
    ///   on it made the gauge structurally unreachable.
    /// - **retry-exhausted** — the cross-sweep [`MissLedger`] has spent this id's
    ///   budget against unchanged peer evidence.
    ///
    /// Classified at DISCOVERY from the local projection alone (no conductor
    /// call): the same `declared_head_for` predicate `stamp_declared_head_mode`
    /// uses to decide `SkippedDeclared`, so the two cannot drift apart.
    divergent_refused: usize,
    /// Gap ids the cross-sweep [`MissLedger`] held back this sweep. Published on
    /// `elohim_projection_reconcile_exhausted{stream="content"}`, which was
    /// structurally pinned to 0 before the ledger existed (the tracker is rebuilt
    /// per sweep, so its own `exhausted_count` can never fire across sweeps).
    exhausted_persistent: usize,
    peers_asked: usize,
    ids_discovered: usize,
    local_anchored: usize,
    /// Peer-ADVERTISED canonical-head declarations harvested from this sweep's
    /// inventory responses — the input to the adopt-before-author pre-flight's
    /// peer arm.
    ///
    /// Populated for EVERY advertised id, not just the gap set: a row this peer
    /// has no anchor for is not a "gap" the heal leg tracks, yet it is precisely
    /// the row the witness sweeps are about to mint a competing root for.
    peer_head_hints: crate::services::head_adoption::PeerHeadHints,
    /// SPIN-discharge evidence (2026-08-14): `content_id → advertising peer`
    /// for the ACTIONABLE anchor-divergent ids this sweep ADMITTED — the exact
    /// population `known_divergent{stream="content"}` publishes. One authority
    /// plane below [`Self::peer_head_hints`]: an anchor advertisement, never a
    /// declaration. Consumed by the heal leg's `Refreshed` admission and by
    /// `AdoptContext::divergent_advertisers`.
    divergent_actionable_advertisers: std::collections::HashMap<String, String>,
    /// This arm actually OBSERVED the state it reports — see
    /// [`ReaDiscovery::measured`].
    measured: bool,
}

impl ContentDiscovery {
    /// Empty discovery (db unavailable this tick) — the heal leg has nothing to
    /// do. `peers_asked` records how many peers answered before the db failure so
    /// the discovery log stays honest. UNMEASURED by construction.
    fn empty(peers_asked: usize) -> Self {
        Self {
            tracker: GapTracker::new(MAX_RETRIES),
            discovered_by: std::collections::HashMap::new(),
            divergent_anchor: 0,
            divergent_refused: 0,
            exhausted_persistent: 0,
            peers_asked,
            ids_discovered: 0,
            local_anchored: 0,
            peer_head_hints: crate::services::head_adoption::PeerHeadHints::new(),
            divergent_actionable_advertisers: std::collections::HashMap::new(),
            measured: false,
        }
    }
}

/// How ONE advertised content id classifies against the local projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContentGap {
    /// Not present locally — SKIP. Absence is the shard/acquisition plane's job;
    /// the content reconcile NEVER fabricates a row (`stamp_declared_head` is
    /// existing-row-only by construction).
    AbsentLocal,
    /// Present but un-anchored (`dht_anchor_hash` NULL). Heal: the own conductor
    /// stamps the notary anchor. This is scenario 2 — the bulk-seeded row that
    /// never saw its `ContentCommitted`.
    ///
    /// The predicate is ANCHOR-ONLY and reach-agnostic. It deliberately does NOT
    /// mean "absent from the distribution-safe advertised set" — see
    /// [`ContentGap::ReachScoped`] for why collapsing those two froze a fleet.
    AnchorGap,
    /// Present AND anchored, but held at a reach outside
    /// `DISTRIBUTION_SAFE_REACH` — so it is absent from this node's advertised
    /// inventory while a peer advertises the same id. NOT a gap, and never
    /// enqueued for heal.
    ///
    /// ## Why this class exists (the freeze it ends)
    ///
    /// `classify_content_gap` used to answer "is it anchored?" by probing the
    /// distribution-safe-FILTERED map (`list_content_anchor_inventory`) while
    /// answering "is it present?" reach-agnostically (`content_ids_present`).
    /// An anchored row held at a scoped reach satisfies the first and fails the
    /// second, so it classified as `AnchorGap` — "un-anchored" — forever:
    ///
    /// - heal stamps ANCHORS and never widens reach, so the row cannot leave the
    ///   set by being healed;
    /// - `local_total` counts distribution-safe rows only, so it cannot leave by
    ///   being counted either.
    ///
    /// Measured on alpha 2026-08-19: matthew reported `gaps{content}=2585`
    /// against `reanchorPending=1` — exactly ONE genuinely NULL-anchor row, so
    /// ~2584 of the "anchor gaps" were this class. `local_total` sat at 2466 for
    /// 7 days (2445→2466), `healed{content}` was 0 over 24h fleet-wide, and the
    /// permanent gap floor kept `divergent_actionable` from ever settling — which
    /// is what made the fleet-quiesce gate unmeasurable (edge #1367-#1369).
    ///
    /// Reach is EARNED and per-node (orthogonal to head and replication), so a
    /// peer holding a row at a wider reach than we do is not a convergence
    /// defect. Counting it as one was the bug. This class is counted and
    /// reported so the population stays visible, never actioned.
    ReachScoped,
    /// Present + anchored, but the local anchor disagrees with a NON-EMPTY peer
    /// anchor. Verify-gap: the own conductor decides who is right (we re-stamp
    /// OUR conductor's head; we never adopt the peer's value). Counts as a
    /// divergence.
    Divergent,
    /// Anchors agree, or the peer advertised no anchor — nothing to do.
    InSync,
}

/// Pure diff for ONE advertised content id (the notary invariant, Leg 4).
///
/// `present` is reach-agnostic local presence (`content_ids_present`);
/// `anchored_any_reach` is the reach-agnostic anchored id set
/// (`anchored_content_ids_any_reach`); `local_anchors` is the local anchored +
/// distribution-safe set (`list_content_anchor_inventory`); `peer_anchor` is the
/// anchor a peer advertised for the id (`None`/empty ⇒ the peer is itself
/// un-anchored, which is never divergence evidence).
///
/// The two anchor sets are BOTH required and are not interchangeable: the first
/// answers "is it anchored?", the second answers "is it advertisable?". Probing
/// only the second makes an anchored-but-scoped row read as un-anchored — the
/// conflation documented on [`ContentGap::ReachScoped`].
fn classify_content_gap(
    id: &str,
    present: &std::collections::HashSet<String>,
    anchored_any_reach: &std::collections::HashSet<String>,
    local_anchors: &std::collections::HashMap<String, String>,
    peer_anchor: Option<&str>,
) -> ContentGap {
    if !present.contains(id) {
        return ContentGap::AbsentLocal;
    }
    // Two SEPARATE questions. "Not in `local_anchors`" means "not advertisable",
    // which is only an anchor gap when the row is also genuinely un-anchored.
    if !local_anchors.contains_key(id) && anchored_any_reach.contains(id) {
        return ContentGap::ReachScoped;
    }
    match local_anchors.get(id) {
        None => ContentGap::AnchorGap,
        Some(local) => match peer_anchor {
            Some(pa) if !pa.is_empty() && pa != local.as_str() => ContentGap::Divergent,
            _ => ContentGap::InSync,
        },
    }
}

/// Discovery phase of the `content` reconcile (Leg 4, steps 1–4). No conductor
/// call happens here — [`heal_content`] owns step 5.
///
/// 1. Build the local anchored+distribution-safe inventory (`id → anchor`).
/// 2. Ask every connected peer for its `ProjectionInventory { content }`.
/// 3. One `content_ids_present` query resolves reach-agnostic local presence for
///    every advertised id.
/// 4. Diff each advertised `(id, peer_anchor)` via [`classify_content_gap`]:
///    absent → SKIP; un-anchored → anchor-gap; anchor-divergent → verify-gap +
///    divergence count. Anchor-gap ∪ divergent ids feed a per-sweep
///    [`GapTracker`] on the shared rails.
///
/// **Re-detect semantics.** The tracker is rebuilt each sweep, so its per-sweep
/// `MAX_RETRIES` never permanently drops a gap: a divergence or anchor-gap that
/// persists in SQL is recomputed from the inventory diff on the NEXT sweep and
/// re-enqueued afresh. `MAX_RETRIES` only bounds within-sweep churn (and the heal
/// leg attempts each gap once per sweep, so it is effectively a floor).
async fn discover_content(
    p2p: &dyn ReconcilePeers,
    pool: &DbPool,
    window: &mut InventoryWindow,
    misses: &mut MissLedger,
) -> ContentDiscovery {
    let app_ctx = crate::db::AppContext::default_lamad();
    // Rotating window offset for this sweep (advanced after the peer loop).
    let sweep_offset = window.offset_for(PROJECTION_INVENTORY_TABLE_CONTENT);
    let mut max_peer_total: u64 = 0;

    // (1) Local anchored inventory: id → anchor. Only anchored + distribution-
    // safe rows (the same set this node advertises). Absent / un-anchored rows
    // are resolved via presence below. Offset 0 / i64::MAX: the LOCAL diff needs
    // the WHOLE local set (the rotating window only bounds the PEER ask).
    let (local_anchors, anchored_any_reach, requester_head_corpus_digest): (
        std::collections::HashMap<String, String>,
        std::collections::HashSet<String>,
        Option<String>,
    ) = {
        let mut conn = match pool.get() {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[content]: db conn failed; skipping sweep");
                return ContentDiscovery::empty(0);
            }
        };
        let local_anchors = match crate::db::content_diesel::list_content_anchor_inventory(
            &mut conn,
            &app_ctx,
            0,
            i64::MAX,
        ) {
            Ok((rows, _total)) => rows
                .into_iter()
                .map(|r| (r.id, r.dht_anchor_hash))
                .collect(),
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[content]: local inventory failed; skipping sweep");
                return ContentDiscovery::empty(0);
            }
        };
        // Reach-AGNOSTIC anchored ids. Separate from `local_anchors` on purpose:
        // that map is distribution-safe filtered (it is what we ADVERTISE), and
        // using it to answer "is this row anchored?" mislabels every
        // anchored-but-scoped row as an un-anchored gap it can never leave.
        let anchored_any_reach = match crate::db::content_diesel::anchored_content_ids_any_reach(
            &mut conn, &app_ctx,
        ) {
            Ok(set) => set,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[content]: anchored-id set failed; skipping sweep");
                return ContentDiscovery::empty(0);
            }
        };

        let requester_head_corpus_digest = if crate::config::head_corpus_digest_enabled() {
            match crate::db::content_diesel::head_corpus_digest_readiness(&mut conn, &app_ctx) {
                Ok(readiness) => {
                    let advertised = advertised_head_corpus_digest(true, &readiness);
                    match &readiness {
                        crate::db::content_diesel::HeadCorpusDigestReadiness::Ready {
                            total,
                            ..
                        } => tracing::debug!(
                            target: "elohim_storage::projection_reconcile",
                            total,
                            advertised = advertised.is_some(),
                            "projection-reconcile[content]: local head corpus digest ready"
                        ),
                        crate::db::content_diesel::HeadCorpusDigestReadiness::Amber { pending } => {
                            tracing::info!(
                                target: "elohim_storage::projection_reconcile",
                                pending,
                                "projection-reconcile[content]: suppressing head corpus digest during local amber window"
                            )
                        }
                    }
                    advertised
                }
                Err(e) => {
                    tracing::warn!(
                        target: "elohim_storage::projection_reconcile",
                        error = %e,
                        "projection-reconcile[content]: head corpus readiness query failed; sending ordinary inventory request"
                    );
                    None
                }
            }
        } else {
            None
        };
        (
            local_anchors,
            anchored_any_reach,
            requester_head_corpus_digest,
        )
    };
    let local_anchored = local_anchors.len();

    // (2) Ask connected peers for their content inventory. Collect all entries
    // first, then diff once presence is known.
    let peers = p2p.list_peers().await;
    let mut peers_asked = 0usize;
    let mut ids_discovered = 0usize;
    // id → first peer that advertised it (for the heal WARN).
    let mut discovered_by: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    // id → first NON-EMPTY advertised anchor (for divergence diffing).
    let mut advertised_anchor: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    // id → first advertised DECLARATION (adopt-before-author hint). Kept apart
    // from `advertised_anchor` on purpose: an anchor and a declaration are
    // different claims, and only the latter authorizes an adoption attempt.
    let mut peer_head_hints = crate::services::head_adoption::PeerHeadHints::new();

    for peer in &peers {
        let request = ViewFederationRequest {
            view_kind: ViewKind::ProjectionInventory {
                filter: None,
                table: PROJECTION_INVENTORY_TABLE_CONTENT.to_string(),
            },
            agent_cid: p2p.agent_pubkey().to_string(),
            request_id: uuid::Uuid::new_v4().to_string(),
            // Rotating window: this sweep asks for the page at `sweep_offset`.
            inventory_offset: Some(sweep_offset),
            head_corpus_digest: requester_head_corpus_digest.clone(),
        };
        // Q11 atomic timing budget: the inventory-page RPC itself, per peer
        // per table — timed regardless of outcome (a timeout is a real cost).
        let inventory_page_started = std::time::Instant::now();
        let call_result = p2p
            .view_federate(&peer.peer_id, request, PEER_TIMEOUT)
            .await;
        crate::metrics::observe_atom_duration(
            crate::metrics::ConvergenceAtom::InventoryPage,
            inventory_page_started.elapsed(),
        );
        let resp = match call_result {
            Ok(r) => r,
            Err(_) => continue, // peer offline/timeout — discovery is best-effort
        };
        peers_asked += 1;

        let payload: ProjectionInventoryPayload = match serde_json::from_value(
            resp.slice.payload.0.clone(),
        ) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(
                    target: "elohim_storage::projection_reconcile",
                    peer = %peer.peer_id,
                    error = %e,
                    "projection-reconcile[content]: peer inventory payload undecodable; skipping peer"
                );
                continue;
            }
        };

        if payload.in_sync == Some(true) {
            tracing::info!(
                target: "elohim_storage::projection_reconcile",
                peer = %peer.peer_id,
                peer_total = payload.total,
                "projection-reconcile[content]: peer head corpus is in sync; inventory diff skipped"
            );
            continue;
        }

        // Honest total (Fix 2a) drives the window and truncation observability:
        // when `total > entries.len()` the peer inventory is WINDOWED — ids
        // outside this page are unknown-this-sweep, not absent. This arm classifies
        // only ADVERTISED ids (classify_content_gap below), so it never concludes
        // absence/in-sync about a non-advertised id; the window covers the rest.
        max_peer_total = max_peer_total.max(payload.total as u64);
        // Offset-aware (see discover_rea): rows remain beyond this page only when
        // offset + served < total, so the final page of a window is not
        // mislabelled "windowed".
        let windowed =
            (sweep_offset as usize).saturating_add(payload.entries.len()) < payload.total;

        tracing::info!(
            target: "elohim_storage::projection_reconcile",
            peer = %peer.peer_id,
            entries = payload.entries.len(),
            peer_total = payload.total,
            offset = sweep_offset,
            windowed = windowed,
            "projection-reconcile[content]: peer inventory received"
        );

        ids_discovered += payload.entries.len();
        for entry in &payload.entries {
            discovered_by
                .entry(entry.id.clone())
                .or_insert_with(|| peer.peer_id.clone());
            if !entry.dht_anchor_hash.is_empty() {
                advertised_anchor
                    .entry(entry.id.clone())
                    .or_insert_with(|| entry.dht_anchor_hash.clone());
            }
            // Additive field — absent from a pre-cure peer, which simply
            // contributes no hint. First advertiser still WINS (same or-insert
            // discipline as the anchor above): the pre-flight asks exactly one
            // peer for the Record and, if that fails, retries next sweep rather
            // than fanning out.
            //
            // ADVERTISER DIVERSITY (2026-08-03). The later advertisers of the
            // SAME head — which this loop has always seen and always discarded —
            // are now RETAINED as alternate couriers. First-advertiser-wins
            // routinely hinted a 100%-CFS-throttled conductor while idle peers
            // holding the same genesis-seeded rows were never asked, which is
            // why adopt-before-author had never minted. Retaining them costs one
            // capped string vec per id and changes nothing about WHICH head is
            // adopted (see `PeerHeadHint::alternates` on why a differing head is
            // deliberately not recorded).
            if let Some(head) = entry
                .declared_head_action_hash
                .as_deref()
                .map(str::trim)
                .filter(|h| !h.is_empty())
            {
                match peer_head_hints.entry(entry.id.clone()) {
                    std::collections::hash_map::Entry::Vacant(slot) => {
                        slot.insert(crate::services::head_adoption::PeerHeadHint::sole(
                            head.to_string(),
                            entry.declared_head_at,
                            peer.peer_id.clone(),
                        ));
                    }
                    std::collections::hash_map::Entry::Occupied(mut slot) => {
                        let hint = slot.get_mut();
                        // bounded-work: at most ALTERNATE_ADVERTISER_CAP extra
                        // peer ids per id, so the hint map stays O(ids) with a
                        // small constant regardless of mesh size.
                        if hint.head_action_hash == head
                            && hint.peer_id != peer.peer_id
                            && hint.alternates.len()
                                < crate::services::head_adoption::ALTERNATE_ADVERTISER_CAP
                            && !hint.alternates.iter().any(|p| p == &peer.peer_id)
                        {
                            hint.alternates.push(peer.peer_id.clone());
                        }
                    }
                }
            }
        }
    }

    // Advance the rotating window for the next sweep (wraps at the largest total).
    window.advance(
        PROJECTION_INVENTORY_TABLE_CONTENT,
        sweep_offset,
        max_peer_total,
    );
    // Window-progress companions, measured-gated (see the REA arm's twin call).
    if peers_asked > 0 {
        crate::metrics::set_projection_reconcile_window_gauges(
            "content",
            u64::from(sweep_offset),
            max_peer_total.min(MAX_INVENTORY_WINDOW_TOTAL),
        );
    }

    // (3) One presence query for the whole advertised union (reach-agnostic).
    let advertised_ids: Vec<String> = discovered_by.keys().cloned().collect();
    let present: std::collections::HashSet<String> = {
        let mut conn = match pool.get() {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[content]: db conn failed for presence; skipping heal");
                return ContentDiscovery::empty(peers_asked);
            }
        };
        // Chunk under SQLite's bound-variable limit (SQLITE_MAX_VARIABLE_NUMBER,
        // ~999 on older builds) — `content_ids_present`'s own doc requires callers
        // to chunk large id sets (content_diesel.rs:996). A >limit federation
        // inventory would otherwise error the WHOLE presence query and silently
        // drop the sweep into a no-heal tick. Merge per-chunk results.
        const PRESENCE_CHUNK: usize = 500;
        let mut acc = std::collections::HashSet::new();
        for chunk in advertised_ids.chunks(PRESENCE_CHUNK) {
            match crate::db::content_diesel::content_ids_present(&mut conn, &app_ctx, chunk) {
                Ok(s) => acc.extend(s),
                Err(e) => {
                    tracing::warn!(error = %e, "projection-reconcile[content]: presence query failed; skipping heal");
                    return ContentDiscovery::empty(peers_asked);
                }
            }
        }
        acc
    };

    // (4) Classify → gap set (anchor-gap ∪ divergent). Absent + in-sync are dropped.
    let mut gap_ids: Vec<String> = Vec::new();
    let mut divergent_ids: Vec<String> = Vec::new();
    let mut divergent_anchor = 0usize;
    // Anchored rows this node holds at a scoped reach while a peer advertises
    // them. Counted for visibility, never enqueued — see `ContentGap::ReachScoped`.
    let mut reach_scoped = 0usize;
    let mut resolved_ids: Vec<&String> = Vec::new();
    for id in &advertised_ids {
        match classify_content_gap(
            id,
            &present,
            &anchored_any_reach,
            &local_anchors,
            advertised_anchor.get(id).map(String::as_str),
        ) {
            ContentGap::AbsentLocal | ContentGap::InSync => resolved_ids.push(id),
            ContentGap::ReachScoped => {
                reach_scoped += 1;
                resolved_ids.push(id);
            }
            ContentGap::AnchorGap => gap_ids.push(id.clone()),
            ContentGap::Divergent => {
                divergent_anchor += 1;
                divergent_ids.push(id.clone());
                gap_ids.push(id.clone());
            }
        }
    }

    // (4b) Split the divergence into ACTIONABLE and REFUSED, locally and with no
    // conductor call — one batch read of the same `declared_head_action_hash`
    // column `stamp_declared_head_mode` consults to return `SkippedDeclared`.
    //
    // A row that already carries a declared head is one heal is FORBIDDEN to move
    // (canonical channels own it). Counting it as unresolved divergence is what
    // pinned `elohim_projection_reconcile_converged` at 0 fleet-wide: the refusal
    // is permanent until a canonical channel fires, so the gauge could never move
    // no matter how well the heal leg worked.
    //
    // A read failure is conservative in the HONEST direction: no declarations
    // known ⇒ nothing adjudicated ⇒ the divergence still defeats convergence.
    let mut declared_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    if !divergent_ids.is_empty() {
        match pool.get() {
            Ok(mut conn) => {
                match crate::db::content_diesel::declared_heads_for(
                    &mut conn,
                    &app_ctx,
                    &divergent_ids,
                ) {
                    Ok(declared) => declared_ids = declared.into_keys().collect(),
                    Err(e) => tracing::warn!(
                        error = %e,
                        "projection-reconcile[content]: declared-head classification failed; \
                         counting all divergence as unadjudicated this sweep"
                    ),
                }
            }
            Err(e) => tracing::warn!(
                error = %e,
                "projection-reconcile[content]: db conn failed for declared-head classification; \
                 counting all divergence as unadjudicated this sweep"
            ),
        }
    }

    // Publish the anchored-but-scoped-reach population. Measured-gated like the
    // window gauges: with no peer answering, 0 would be an unmeasured zero rather
    // than an observation.
    if peers_asked > 0 {
        crate::metrics::set_projection_reconcile_reach_scoped("content", reach_scoped as u64);
    }
    if reach_scoped > 0 {
        tracing::info!(
            target: "elohim_storage::projection_reconcile",
            reach_scoped,
            gaps = gap_ids.len(),
            "projection-reconcile[content]: peers advertise ids this node holds at a scoped \
             reach — counted, not enqueued (reach is earned per-node, not a divergence)"
        );
    }

    // (4c) Cross-sweep retry budget (see [`MissLedger`]): drop gap ids whose
    // budget is spent against unchanged peer evidence, so the sweep stops
    // re-asking the conductor about the same ~1000 rows forever. An id held back
    // here is ADJUDICATED — it joins `divergent_refused` when it is a divergence,
    // and is published on the exhausted gauge either way.
    let mut exhausted_persistent = 0usize;
    let mut exhausted_divergent = 0usize;
    let divergent_set: std::collections::HashSet<&String> = divergent_ids.iter().collect();
    let mut admitted: Vec<String> = Vec::with_capacity(gap_ids.len());
    // SPIN-discharge evidence: the ADMITTED share of actionable divergence,
    // with the peer that advertised each id — exactly the population the
    // `known_divergent` gauge publishes, which is the population the discharge
    // arm exists to drain.
    let mut divergent_actionable_advertisers: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for id in gap_ids {
        let evidence = advertised_anchor.get(&id).map(String::as_str).unwrap_or("");
        let actionable_divergent = divergent_set.contains(&id) && !declared_ids.contains(&id);
        match misses.admit(
            PROJECTION_INVENTORY_TABLE_CONTENT,
            &id,
            evidence,
            // ACTIONABLE divergence only — excludes the refused-declared
            // partition (`declared_ids`, :4c above). A refused-declared id is
            // PERMANENT (heal is forbidden to move it until a canonical
            // channel fires), so counting it here would make
            // `known_divergent{content}` read ≈ the whole refused population
            // (matthew: ~6071) and never drain — the exact total-shaped trap
            // `divergent_actionable` exists to avoid on the per-sweep gauge.
            actionable_divergent,
        ) {
            Admission::Retry => {
                if actionable_divergent {
                    if let Some(peer) = discovered_by.get(&id) {
                        divergent_actionable_advertisers.insert(id.clone(), peer.clone());
                    }
                }
                admitted.push(id)
            }
            Admission::Exhausted => {
                exhausted_persistent += 1;
                // Count ONLY ids the declaration predicate did not already
                // adjudicate — the two buckets partition the divergence set, so
                // an id in both must not be counted twice.
                if divergent_set.contains(&id) && !declared_ids.contains(&id) {
                    exhausted_divergent += 1;
                }
            }
        }
    }
    let divergent_refused = declared_ids.len().saturating_add(exhausted_divergent);
    for id in resolved_ids {
        misses.resolved(PROJECTION_INVENTORY_TABLE_CONTENT, id);
    }

    // Feed the gap set through a fresh per-sweep tracker on the shared rails
    // (empty local set → every gap id becomes pending, under MAX_RETRIES).
    let mut tracker = GapTracker::new(MAX_RETRIES);
    tracker.discover(admitted);

    ContentDiscovery {
        tracker,
        divergent_actionable_advertisers,
        discovered_by,
        divergent_anchor,
        divergent_refused,
        exhausted_persistent,
        peers_asked,
        ids_discovered,
        local_anchored,
        peer_head_hints,
        // See `ReaDiscovery`'s twin field for the why: OBSERVED, not merely
        // "no error thrown" — a peer-partition sweep (every `view_federate`
        // call errored) must not read as measured.
        measured: peers_asked > 0,
    }
}

/// Heal phase of the `content` reconcile (Leg 4, step 5): for each discovered
/// gap, `content_store::resolve_content_head(id)` on the OWN conductor →
/// [`stamp_declared_head`] (verified stamp); `None` → `mark_failed`, retried next
/// sweep. Returns a [`ContentHealOutcome`] — the convergence counts plus the
/// ids the own conductor could not resolve at all, which
/// [`witness_ghost_anchors`] narrows to the ghost-anchor class. Runs only once the lamad bridge
/// is up; scheduled single-flight OFF the discovery ticker (see `main.rs`).
/// `stamp_declared_head` is existing-row-only and idempotent, so a heal is safe
/// under duplicate delivery. A heal logs WARN naming the id and discovering peer.
/// DRAIN LEVER 1: the content heal leg's bounded-concurrency resolve pipeline.
///
/// **Concerns:** C6a (`fanout` IS the concurrency budget, and it is the ONLY
/// thing this function widens — never the slice, never the wall clock).
///
/// **Contract tests:** [`tests::the_resolve_pipeline_respects_its_fanout_bound`],
/// [`tests::a_fanout_of_one_is_the_sequential_leg`],
/// [`tests::the_resolve_pipeline_yields_in_order`].
///
/// Yields `(id, answer)` **in input order** with at most `fanout` resolves in
/// flight. In-order delivery is what lets the caller's apply half stay the exact
/// sequential body it always was: every mutation of the tracker, the counters and
/// the candidate lists happens on one task, in one order, with no lock. Only the
/// I/O is concurrent.
///
/// A separate function rather than an inline stream because the concurrency bound
/// is the claim worth testing and a conductor cannot be stood up in a unit test —
/// this seam lets an instrumented resolver assert the bound on the SAME code the
/// leg runs.
///
/// `fanout` is clamped to at least 1 (a zero would silently produce a stream that
/// yields nothing); 1 is exactly the pre-lever sequential leg.
///
/// Generic over the UNIT of work `U`, not hard-wired to one id: L1 changed the
/// unit from `String` (one id per conductor round-trip) to `Vec<String>` (a
/// batch per round-trip) WITHOUT changing a single property this function is
/// tested for. That is the point of the parameter — the fan-out bound, the
/// bound on future creation, and the in-order delivery are the same claims
/// about the same code either way.
fn resolve_pipeline<'a, U, F, Fut, T>(
    units: &'a [U],
    fanout: usize,
    resolve: F,
) -> impl futures::Stream<Item = (U, T)> + 'a
where
    U: Clone + 'a,
    F: Fn(&'a U) -> Fut + 'a,
    Fut: std::future::Future<Output = T> + 'a,
{
    use futures::stream::StreamExt as _;
    // `map` is LAZY and `buffered` pulls at most `fanout` items ahead, so
    // `resolve` is invoked at most `fanout` times before the caller consumes an
    // answer — the bound is on future CREATION as well as on polling.
    futures::stream::iter(units.iter())
        .map(move |unit| {
            let fut = resolve(unit);
            async move { (unit.clone(), fut.await) }
        })
        .buffered(fanout.max(1))
}

/// DRAIN LEVER 2's apply half: give each replayed id exactly the effect the live
/// conductor-missing arm gives it, minus the round-trip. Returns how many ids
/// were counted as conductor-missing.
///
/// **Concerns:** C3 (a replay is a DEFERRAL of the question, never a terminality
/// verdict — every id here stays pending-or-failed and stays a candidate).
///
/// **Contract tests:** [`tests::a_replayed_id_gets_the_missing_arms_full_effect`],
/// [`tests::a_replayed_id_is_never_marked_completed`].
///
/// The three effects are load-bearing and must stay in lockstep with the
/// `Ok(None)` arm in [`heal_content`]:
///
/// 1. **ghost candidate** — the ghost sweep narrows this list to rows that claim
///    an anchor; dropping the id here would hide it from the witness path.
/// 2. **adopt candidate** (when a peer advertises a declaration) — this is the
///    id's `try_obey_visible_election` probe, the ONLY arm that converges the
///    conductor-missing class. Skipping the resolve must never skip the probe.
/// 3. **`mark_failed`** — honest: we did not heal it, so `caught_up` cannot be
///    falsely satisfied by a replay. `mark_completed` here would be the lie that
///    turns a throughput lever into a converged-gauge forgery.
fn apply_replayed_missing(
    replayed: &[String],
    tracker: &mut GapTracker,
    peer_head_hints: &crate::services::head_adoption::PeerHeadHints,
    ghost_candidates: &mut Vec<String>,
    adopt_candidates: &mut Vec<AdoptCandidate>,
) -> usize {
    for id in replayed {
        ghost_candidates.push(id.clone());
        if conductor_missing_should_route_to_adopt(peer_head_hints.contains_key(id)) {
            adopt_candidates.push(AdoptCandidate {
                id: id.clone(),
                head: None,
            });
        }
        tracker.mark_failed(id);
        crate::metrics::inc_projection_heal_outcome(
            "content",
            HealOutcomeKind::MissingDeferred.label(),
        );
    }
    replayed.len()
}

#[allow(clippy::too_many_arguments)]
async fn heal_content(
    tracker: &mut GapTracker,
    discovered_by: &std::collections::HashMap<String, String>,
    pool: &DbPool,
    pacing: &HealPacing,
    peer_head_hints: &crate::services::head_adoption::PeerHeadHints,
    divergent_actionable: &std::collections::HashMap<String, String>,
    resolver: &dyn crate::services::head_batch_resolver::HeadBatchResolver,
    receipts: &ReadReceipts,
) -> ContentHealOutcome {
    let app_ctx = crate::db::AppContext::default_lamad();
    let mut ghost_candidates: Vec<String> = Vec::new();
    let mut adopt_candidates: Vec<AdoptCandidate> = Vec::new();

    // (5) Heal each gap from the OWN conductor (verified stamp), bounded by the
    // content leg budget so a saturated conductor lands SOME rows per tick and the
    // leg recycles instead of grinding for hours (the incident). Runs AFTER `heal_rea`
    // so the small REA backlog is never starved behind this large content queue.
    let leg_start = std::time::Instant::now();
    let mut healed = 0usize;
    let mut conductor_missing = 0usize;
    let mut circuit = HealCircuit::new(pacing.circuit_timeout_threshold);

    // ── DRAIN LEVER 2: replay the predictable answers, free ──────────────────
    //
    // `Ok(None)` is this leg's dominant outcome and it is a predictable repeat
    // within a sweep horizon: only the author/obey arms (which run LATER in this
    // same tick, on their own budget) can change it. Replaying it reproduces the
    // conductor-missing arm's effect EXACTLY — same ghost candidate, same adopt
    // routing, same `mark_failed` — while spending no wall clock, so the whole
    // 120s goes to ids whose answer is genuinely unknown.
    //
    // NOT an exclusion and NOT a terminality claim: the id stays a gap, stays in
    // the tracker, and keeps its `try_obey_visible_election` probe in the adopt
    // arm every sweep. See `services::heal_backoff` for the three automated
    // exits.
    let replay_window = crate::config::heal_missing_backoff_window();
    let (replayed, to_resolve): (Vec<String>, Vec<String>) = tracker
        .pending_ids()
        .into_iter()
        .partition(|id| crate::services::heal_backoff::should_replay(id, replay_window));
    let ghost_replayed: std::collections::HashSet<String> = replayed.iter().cloned().collect();
    conductor_missing += apply_replayed_missing(
        &replayed,
        tracker,
        peer_head_hints,
        &mut ghost_candidates,
        &mut adopt_candidates,
    );
    // The deliberate exception: a replayed missing verdict consumes an owed
    // re-admission read (see [`ReadReceipts`]).
    for id in &replayed {
        receipts.replayed(PROJECTION_INVENTORY_TABLE_CONTENT, id);
    }

    // ── DRAIN LEVER 1: resolve the rest with bounded fan-out ─────────────────
    //
    // `buffered` keeps exactly `fanout` conductor round-trips in flight and
    // yields answers IN ORDER, so the apply half below is byte-for-byte the
    // sequential body it replaces — every mutation of `tracker`, the counters
    // and the candidate lists still happens on one task, in one order, with no
    // lock. Only the I/O is concurrent.
    //
    // `fanout = 1` reproduces the pre-lever leg exactly (one in flight, applied
    // immediately), so the knob is its own OFF switch.
    //
    // BOUNDED OVERSHOOT, stated: when the wall-clock budget or the circuit trips
    // mid-pipeline, up to `fanout - 1` resolves have already been issued.
    // Dropping the stream cancels them at their next await point. That is a
    // bounded, one-time cost per leg and is the price of not paying the latency
    // serially — it never widens the slice, only the concurrency.
    use futures::stream::StreamExt as _;
    // The UNIT is now a CHUNK of ids, not one id. `resolve_pipeline` is
    // unchanged in every property it is tested for (bounded creation, bounded
    // polling, IN-ORDER delivery) — only its unit type moved, which is what
    // keeps the apply half below the same sequential body it always was.
    //
    // FAN-OUT DROPS 8 -> 2. Each call now carries up to `batch_size` ids, so
    // keeping the single-id fan-out would multiply the conductor's CONCURRENT
    // load by the batch size. The write-guard constraint permits collapsing
    // round-trips at flat read-permit cost and nothing else.
    let fanout = pacing.head_batch_fanout;
    let batch_size = head_batch_budget_current();
    crate::metrics::set_head_batch_size(HEAD_BATCH_EXTERN_HEADS, batch_size);
    let chunks: Vec<Vec<String>> = to_resolve
        .chunks(batch_size.max(1))
        .map(<[String]>::to_vec)
        .collect();
    let resolves = resolve_pipeline(&chunks, fanout, |chunk| {
        call_with_retry(pacing, move || {
            // LOCAL-only resolve — the heal loop must not stall on a cold arc.
            // `Resolved(None)` from this extern is "not in my local view YET",
            // never authoritative absence; the HTTP author gate and the
            // adoption pre-flight keep using the Network variant for that
            // reason.
            resolver.resolve_heads(chunk, pacing.batch_extern_budget)
        })
    });
    futures::pin_mut!(resolves);

    let mut batch_calls = 0usize;
    let mut batch_unattempted = 0usize;
    while let Some((chunk, attempt)) = resolves.next().await {
        circuit.record(&attempt.result);
        batch_calls += 1;
        let retried = attempt.retried;
        let resolution = match attempt.result {
            Ok(r) => r,
            // ── CALL-LEVEL INFRASTRUCTURE FAILURE ────────────────────────────
            //
            // The conductor delivered NO answer of any kind. Every id in this
            // chunk goes BACK TO PENDING with backoff (the next sweep, ~300s):
            // no `mark_failed` (that would burn `MAX_RETRIES` and poison the
            // `MissLedger` for ids the conductor never spoke about), and no
            // single-id fallback (that would multiply the load on a conductor
            // already refusing work by the batch size).
            Err(e) => {
                let transient = is_transient_conductor_error(&e);
                // BACK OFF. A call that returned no answer at all is the
                // strongest backpressure evidence there is, and this arm used to
                // be silent toward the controller — so a conductor failing every
                // call kept its batch size and additively grew it back on the
                // first success.
                head_batch_budget_penalize();
                crate::metrics::observe_head_batch_call(
                    HEAD_BATCH_EXTERN_HEADS,
                    "call_failed",
                    chunk.len(),
                    Duration::ZERO,
                );
                crate::metrics::inc_projection_heal_outcome_by(
                    "content",
                    HealOutcomeKind::CallFailed.label(),
                    chunk.len(),
                );
                tracing::warn!(
                    target: "elohim_storage::projection_reconcile",
                    error = %e,
                    transient,
                    ids = chunk.len(),
                    "projection-reconcile[content]: BATCH head resolve failed at the CALL level \
                     — every id in this batch returns to pending (never marked failed: the \
                     conductor said nothing about them), retried next sweep"
                );
                // B1 (drain cure): a single call-level failure no longer sheds
                // the WHOLE leg — the already-present `HealCircuit` owns that
                // decision (it just recorded this outcome above). Only shed
                // once the circuit has actually OPENED (consecutive synthetic
                // per-attempt timeouts past `circuit_timeout_threshold`);
                // otherwise give the conductor breathing room and try the
                // NEXT chunk. `head_batch_fanout`, the AIMD batch size, and the
                // 120s leg budget are all untouched — only the shed trigger
                // moves from "1 failure" to "the circuit says so".
                if circuit.is_open() {
                    tracing::warn!(
                        target: "elohim_storage::projection_reconcile",
                        consecutive_timeouts = circuit.consecutive_timeouts(),
                        healed,
                        fanout,
                        "projection-reconcile[content]: OPENED the unresponsive-conductor circuit \
                         on a CALL-level failure — shedding the rest of the leg, remaining gaps \
                         resume next sweep"
                    );
                    break;
                }
                // Per-leg budget (same check as the bottom of the loop below):
                // `continue` alone would skip straight back to
                // `resolves.next().await`, bypassing every other exit this loop
                // has — on a conductor that keeps ANSWERING errors (the circuit
                // only counts NEVER-ANSWERED calls, so an answered
                // `Websocket error: Timeout` never opens it) that made the leg
                // UNBOUNDED, well past `content_leg_budget`, freezing
                // `publish_sweep` and starving the REA arm behind it.
                if leg_start.elapsed() >= pacing.content_leg_budget {
                    tracing::info!(
                        target: "elohim_storage::projection_reconcile",
                        budget_secs = pacing.content_leg_budget.as_secs(),
                        healed,
                        fanout,
                        batch_size,
                        to_resolve = to_resolve.len(),
                        replayed = replayed.len(),
                        "projection-reconcile[content]: heal hit leg budget on a CALL-level \
                         failure — yielding, remaining gaps resume next sweep"
                    );
                    break;
                }
                tokio::time::sleep(pacing.backoff()).await;
                continue;
            }
        };
        head_batch_budget_observe(resolution.admission_wait, resolution.unattempted.len());
        crate::metrics::observe_head_batch_call(
            HEAD_BATCH_EXTERN_HEADS,
            if resolution.via_single_id_fallback {
                "fallback"
            } else {
                "answered"
            },
            chunk.len(),
            resolution.queue_wait,
        );
        // Q11 atomic timing budget: DERIVED from the resolution's own
        // `elapsed_ms`, never a second `Instant` around the same round-trip —
        // one id's share of the batch's in-wasm time.
        if !chunk.is_empty() {
            crate::metrics::observe_atom_duration_ms(
                crate::metrics::ConvergenceAtom::HeadBatchPerId,
                f64::from(resolution.elapsed_ms) / chunk.len() as f64,
            );
        }
        // ── UNATTEMPTED: NEVER STARTED, NEVER A FAILURE ──────────────────────
        //
        // These ids are left in `pending` untouched. `mark_failed` here is THE
        // trap this arm exists to avoid: it would spend a retry budget on ids
        // the coordinator declined to even look at, and the `MissLedger` would
        // exhaust them for a condition that is purely about the coordinator's
        // clock.
        if !resolution.unattempted.is_empty() {
            batch_unattempted += resolution.unattempted.len();
            crate::metrics::add_head_batch_unattempted(
                HEAD_BATCH_EXTERN_HEADS,
                resolution.stop_reason.as_ref().map_or(
                    "none",
                    crate::services::conductor_writes::BatchStopReason::label,
                ),
                resolution.unattempted.len(),
            );
            // A4: the per-row heal-outcome twin of the head-batch-extern series
            // above — before this, an unattempted id burned budget invisibly on
            // the `elohim_projection_heal_outcomes_total` surface (it showed up
            // nowhere; B1 makes it matter more, since a shed-avoided leg can now
            // reach more chunks that stop early on their own budget).
            crate::metrics::inc_projection_heal_outcome_by(
                "content",
                HealOutcomeKind::Unattempted.label(),
                resolution.unattempted.len(),
            );
        }
        let stopped_shared = matches!(
            resolution.stop_reason,
            Some(crate::services::conductor_writes::BatchStopReason::SharedFailure(_))
        );
        for item in resolution.items {
            let id = item.id;
            let answer = item.answer;
            let failure_reason = item.reason;
            // EXECUTED unless the coordinator refused this id for BACKPRESSURE
            // (which says nothing about it). `unattempted` ids never reach this
            // loop and a call-level failure delivered no per-id answer, so
            // neither is executed; both keep an owed re-admission read.
            let refused_for_backpressure = matches!(answer, seam_contracts::Answer::Unreachable)
                && failure_reason.is_some_and(
                    crate::services::conductor_writes::BatchFailureReason::is_backpressure,
                );
            if !refused_for_backpressure {
                receipts.executed(PROJECTION_INVENTORY_TABLE_CONTENT, &id);
            }
            // LEDGER COHERENCE. Any answer other than an observed absence
            // falsifies a cached "missing" for this id, so it must not survive
            // to be replayed — the conductor-missing arm below re-stamps it
            // when the answer IS an observed absence.
            if !matches!(answer, seam_contracts::Answer::Absent) {
                crate::services::heal_backoff::note_resolved(&id);
            }
            // ELECTION-TIER METER. Counted on EVERY answer, before any branch
            // consumes it: `canonical` was previously read only to pick a stamp mode
            // and then discarded, so "does an election even exist for this class?"
            // was unanswerable from telemetry — the question that separates a
            // supply-side deadlock from a gossip lag. An answer that never arrived
            // is not an answer and is deliberately not counted here (the miss and
            // timeout classes below own it).
            if let seam_contracts::Answer::Present(ref head) = answer {
                crate::metrics::inc_content_canonical_answer(head.canonical_tier_label());
            }
            match answer {
                // GAPFILL SELF-ELECTION GUARD. Checked BEFORE the stamp, because the
                // stamp is what makes the divergence terminal (see
                // `gapfill_would_self_elect`). The extra projection read is paid only
                // on the narrow suspicious path — a non-canonical answer for an id a
                // peer is advertising a declaration for.
                seam_contracts::Answer::Present(ref head)
                    if !head.canonical && peer_head_hints.contains_key(&id) && {
                        // Read failure DEFERS (conservative): deferring writes
                        // nothing and the next sweep retries, whereas guessing
                        // "undeclared" and stamping is irreversible.
                        let local_declared = pool.get().ok().and_then(|mut c| {
                            crate::db::content_diesel::declared_head_for(&mut c, &app_ctx, &id).ok()
                        });
                        match local_declared {
                            Some(d) => gapfill_would_self_elect(false, true, d.as_deref()),
                            None => true,
                        }
                    } =>
                {
                    let peer = discovered_by
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| "unknown".to_string());
                    tracing::warn!(
                        target: "elohim_storage::projection_reconcile",
                        content_id = %id,
                        discovered_via_peer = %peer,
                        fallback_head = %head.head_action_hash,
                        "projection-reconcile[content]: REFUSED to GapFill an undeclared row with \
                         this node's own fallback root while a peer advertises a declaration — \
                         deferred to the adopt-before-author arm"
                    );
                    tracker.mark_completed(&id);
                    // Carry the conductor's OWN answer forward. It is a fallback
                    // (non-canonical) here by construction — that is what this arm
                    // matched on — so the pre-flight will see `canonical == false`
                    // and route to the peer/contest arms exactly as before. The
                    // difference is that it now reads that from EVIDENCE rather than
                    // from a blanket `Known(None)` assertion.
                    adopt_candidates.push(AdoptCandidate {
                        id: id.clone(),
                        head: Some(head.clone()),
                    });
                    crate::metrics::inc_projection_heal_outcome(
                        "content",
                        HealOutcomeKind::DeferredToAdopt.label(),
                    );
                }
                seam_contracts::Answer::Present(head) => {
                    match project_authenticated_content_head(&head, pool, &app_ctx) {
                        Ok(crate::db::content_diesel::StampOutcome::Stamped) => {
                            tracker.mark_completed(&id);
                            healed += 1;
                            let peer = discovered_by
                                .get(&id)
                                .cloned()
                                .unwrap_or_else(|| "unknown".to_string());
                            tracing::warn!(
                                target: "elohim_storage::projection_reconcile",
                                content_id = %id,
                                discovered_via_peer = %peer,
                                retried,
                                "projection-reconcile[content]: HEALED content anchor from own conductor (peer discovery)"
                            );
                            crate::metrics::inc_projection_heal_outcome(
                                "content",
                                if retried {
                                    HealOutcomeKind::TimeoutRetried.label()
                                } else {
                                    HealOutcomeKind::Healed.label()
                                },
                            );
                        }
                        Ok(crate::db::content_diesel::StampOutcome::Refreshed) => {
                            // The own conductor answered with the head this row ALREADY
                            // holds: the write refreshed value fields and backfilled the
                            // declaration ordering, but the HEAD did not move — so the
                            // peer-advertised divergence that enqueued this row is
                            // UNCHANGED and will re-enqueue next sweep. Deliberately NOT
                            // counted in `healed` and NOT logged as HEALED: conflating
                            // this no-op with convergence is what made a spinning heal
                            // plane read as a working one (see `StampOutcome::Refreshed`).
                            tracker.mark_completed(&id);
                            tracing::info!(
                                target: "elohim_storage::projection_reconcile",
                                content_id = %id,
                                "projection-reconcile[content]: head unchanged — refreshed row, divergence NOT resolved (own conductor answered the head this row already holds)"
                            );
                            crate::metrics::inc_projection_heal_outcome(
                                "content",
                                HealOutcomeKind::Refreshed.label(),
                            );

                            // SPIN-DISCHARGE ADMISSION (2026-08-14). A Refreshed
                            // outcome against ACTIONABLE anchor divergence is the
                            // undeclared two-way root conflict: both sides hold
                            // genuine roots, neither declared, and this was the
                            // ONLY refusal site with no candidate admission — the
                            // election received a candidate from neither side and
                            // the id spun through the MissLedger forever. Candidate
                            // ADMISSION only; the decision rule answers
                            // `ContestDivergent` (symmetric self-candidacy).
                            //
                            // The election read is conservative on failure —
                            // `(None, true)` reads as election-standing, which the
                            // predicate refuses (a spurious admission re-contests a
                            // decided question; same rule as the declared arm).
                            if crate::config::contest_undeclared_divergence_enabled()
                                && divergent_actionable.contains_key(id.as_str())
                            {
                                let (declared, has_election) = pool
                                    .get()
                                    .ok()
                                    .and_then(|mut c| {
                                        crate::db::content_diesel::declared_head_with_election(
                                            &mut c, &app_ctx, &id,
                                        )
                                        .ok()
                                        .map(|d| (d.head, d.ordering.is_some()))
                                    })
                                    .unwrap_or((None, true));
                                if undeclared_divergence_should_route_to_contest(
                                    head.canonical,
                                    declared.is_some(),
                                    true,
                                    has_election,
                                ) {
                                    adopt_candidates.push(AdoptCandidate {
                                        id: id.clone(),
                                        // The conductor's own (non-canonical) answer,
                                        // already paid for — the pre-flight reads
                                        // `canonical=false` from evidence and its
                                        // divergence input from the same map that
                                        // admitted this id.
                                        head: Some(head.clone()),
                                    });
                                }
                            }

                            // DECLARED-DIVERGENCE ADMISSION (carry-the-election,
                            // 2026-08-31, flag-gated). A DECLARED row whose own
                            // conductor merely ECHOES it back lands here — and until
                            // this admission it reached no candidate list at all, so
                            // the obey arm could never even ask whether a peer
                            // carries the election. That is the frozen fleet class
                            // (2026-08-31: both doorways declared + divergent for
                            // days, refused ~100% per sweep). Admission ONLY: the
                            // decision rule is untouched, and the pre-flight's
                            // carried-election probe
                            // (should_probe_declared_divergence_election) gates the
                            // actual work — a settled row (election standing) or a
                            // vanished divergence admits nothing, which is the
                            // quiescence input. Election-read failure must NOT admit
                            // (conservative, same rule as the arms above).
                            if crate::config::obey_carried_election_enabled()
                                && !head.canonical
                                && (divergent_actionable.contains_key(id.as_str())
                                    || peer_head_hints.contains_key(&id))
                            {
                                let (declared, has_election) = pool
                                    .get()
                                    .ok()
                                    .and_then(|mut c| {
                                        crate::db::content_diesel::declared_head_with_election(
                                            &mut c, &app_ctx, &id,
                                        )
                                        .ok()
                                        .map(|d| (d.head, d.ordering.is_some()))
                                    })
                                    .unwrap_or((None, true));
                                if declared.is_some() && !has_election {
                                    adopt_candidates.push(AdoptCandidate {
                                        id: id.clone(),
                                        head: Some(head.clone()),
                                    });
                                }
                            }
                        }
                        Ok(crate::db::content_diesel::StampOutcome::SkippedDeclared) => {
                            // Row already carries a DIFFERENT declared head — the heal
                            // must not move it (a fresh-boot conductor resolve can fall
                            // through to the root-author election and would resurrect a
                            // superseded head over an adopted canonical one — the
                            // 2026-07-11 20:42:40 regression). Canonical channels own it.
                            tracker.mark_completed(&id);
                            tracing::info!(content_id = %id, "projection-reconcile[content]: row already declared — heal left it to the canonical channels");
                            crate::metrics::inc_projection_heal_outcome(
                                "content",
                                HealOutcomeKind::RefusedDeclared.label(),
                            );

                            // DECLARED-DIVERGENCE ADMISSION. Refusing the stamp is
                            // correct — and, on its own, terminal: this row reached no
                            // candidate list at all, so the DHT election never got a
                            // candidate from the one side that CAN declare (it holds the
                            // chain). Admitting it here is candidate ADMISSION only; the
                            // decision rule is untouched and answers `ContestPeer`.
                            //
                            // The election read is what keeps this from re-admitting a
                            // settled row every sweep, so a read failure must NOT admit
                            // (conservative: a spurious admission re-contests a decided
                            // question, which is the write storm the gate exists to stop).
                            let (declared, has_election) = pool
                                .get()
                                .ok()
                                .and_then(|mut c| {
                                    crate::db::content_diesel::declared_head_with_election(
                                        &mut c, &app_ctx, &id,
                                    )
                                    .ok()
                                    .map(|d| (d.head, d.ordering.is_some()))
                                })
                                .unwrap_or((None, true));
                            let peer_differs = peer_head_hints.get(&id).is_some_and(|h| {
                                declared
                                    .as_deref()
                                    .is_none_or(|d| d.trim() != h.head_action_hash.trim())
                            });
                            if declared_divergence_should_route_to_contest(
                                head.canonical,
                                declared.is_some(),
                                peer_differs,
                                has_election,
                            ) {
                                adopt_candidates.push(AdoptCandidate {
                                    id: id.clone(),
                                    // The conductor's own (non-canonical) answer, already
                                    // paid for — so the pre-flight reads `canonical=false`
                                    // from EVIDENCE and routes to contest.
                                    head: Some(head.clone()),
                                });
                            }
                        }
                        Ok(crate::db::content_diesel::StampOutcome::SkippedStale) => {
                            // The conductor's CANONICAL answer is not provably newer
                            // than the declared head this row already adopted — a
                            // conductor that has not yet integrated the newer canonical
                            // link answers with the OLD canonical record, and stamping
                            // it would move the head BACKWARDS (the 2026-07-12
                            // regression: converged at edge #1187's seam-smoke, healed
                            // back to the superseded head by #1188). Completed, not
                            // failed: retrying yields the same stale answer until the
                            // conductor integrates the newer link, at which point the
                            // next sweep's answer becomes provably newer and stamps.
                            tracker.mark_completed(&id);
                            tracing::info!(content_id = %id, "projection-reconcile[content]: conductor canonical answer not provably newer — heal kept the adopted head");
                            crate::metrics::inc_projection_heal_outcome(
                                "content",
                                HealOutcomeKind::RefusedStale.label(),
                            );
                        }
                        Ok(crate::db::content_diesel::StampOutcome::NoRow) => {
                            // Row vanished between presence check and stamp (rare race).
                            // Nothing to stamp — resolved, not a conductor miss.
                            tracker.mark_completed(&id);
                            tracing::debug!(content_id = %id, "projection-reconcile[content]: stamp found no local row; nothing to do");
                            crate::metrics::inc_projection_heal_outcome(
                                "content",
                                HealOutcomeKind::NoRow.label(),
                            );
                        }
                        Err(e) => {
                            tracing::warn!(content_id = %id, error = %e, "projection-reconcile[content]: stamp failed; retry next sweep");
                            tracker.mark_failed(&id);
                            crate::metrics::inc_projection_heal_outcome(
                                "content",
                                HealOutcomeKind::Failed.label(),
                            );
                        } // SkippedDeclared / SkippedStale / NoRow are benign resolutions
                          // (row already correct or absent): `mark_completed`, no stamp, and
                          // deliberately NOT counted as `healed` so the cure signal (real
                          // stamps) is not inflated by no-op resolutions.
                    }
                }
                seam_contracts::Answer::Absent => {
                    // Conductor can't see it yet (catch-up) — retry on the NEXT
                    // sweep via a fresh inventory diff, never an immediate re-queue.
                    conductor_missing += 1;
                    // GHOST-ANCHOR CANDIDATE (see `witness_ghost_anchors`). This is
                    // the ONLY place the substrate learns "my own conductor has no
                    // chain for an id my projection carries" — `resolve_content_head`
                    // returns `Ok(None)` exactly when BOTH the canonical link and the
                    // per-root chain are locally absent. Collect it here rather than
                    // re-probing later: the answer is already paid for.
                    ghost_candidates.push(id.clone());
                    // LEVER 2 STAMP, on a REAL answer only — never from the replay
                    // path above, so a replay can never extend its own window into
                    // an unbounded hold.
                    crate::services::heal_backoff::note_conductor_missing(&id);
                    // MISSING → PEER-ADOPTION ROUTING (2026-08-01). The ghost sweep
                    // below narrows this list to rows that already CLAIM an anchor,
                    // so a conductor-missing row with a NULL `dht_anchor_hash` — the
                    // dominant `AnchorGap` class — never saw the adopt pre-flight and
                    // went straight to `witness_bootstrap`'s AUTHOR path instead.
                    // Listing it here gives it the pre-flight FIRST (see
                    // `conductor_missing_should_route_to_adopt`); an already-declared
                    // row simply `Hold`s, so this can never double-declare.
                    let routed_to_adopt =
                        conductor_missing_should_route_to_adopt(peer_head_hints.contains_key(&id));
                    if routed_to_adopt {
                        // `Ok(None)`: the conductor answered, and its answer was
                        // "nothing". There is no head to carry, and no canonical
                        // head can exist locally — `Unresolved` is the honest
                        // provenance (see `AdoptCandidate::head`).
                        adopt_candidates.push(AdoptCandidate {
                            id: id.clone(),
                            head: None,
                        });
                    }
                    tracing::debug!(content_id = %id, routed_to_adopt, "projection-reconcile[content]: own conductor returned None; retry next sweep");
                    tracker.mark_failed(&id);
                    crate::metrics::inc_projection_heal_outcome(
                        "content",
                        HealOutcomeKind::Missing.label(),
                    );
                }
                seam_contracts::Answer::Unreachable => {
                    // PER-ITEM `Failed`. The coordinator ANSWERED, with a TYPED
                    // reason, and nothing about this id was established — which is
                    // why it is `Unreachable`, never `Absent`.
                    //
                    // ROUTING BY REASON CLASS (the contract revision's whole point):
                    //
                    //   DETERMINISTIC (`WrongContentId`, `RecordShape`) — re-asking
                    //     produces the SAME refusal, so it is a real per-id failure
                    //     and follows this arm's existing failure accounting
                    //     (`mark_failed`, `Failed` outcome).
                    //   BACKPRESSURE (`PermitTimeout`, `Transport`,
                    //     `ClockUnavailable`, `Unknown`) — a saturated read pool
                    //     says NOTHING about the id. It goes BACK TO PENDING:
                    //     `mark_failed` would burn `MAX_RETRIES` and poison the
                    //     `MissLedger` against a condition the id did not cause.
                    let backpressure = failure_reason.is_some_and(
                        crate::services::conductor_writes::BatchFailureReason::is_backpressure,
                    );
                    // TIMEOUT → PEER-ADOPTION ROUTING (2026-07-29), unchanged. A row
                    // the conductor could not answer for used to fall out of BOTH
                    // candidate lists — neither a ghost (we never observed absence)
                    // nor an adopt candidate — so a conductor that cannot answer
                    // meant the id was simply dropped every sweep, forever. When a
                    // peer advertises a declaration we already hold the verified
                    // path to it: `adopt_deferred_heads` fetches the peer's head
                    // Record over view-federation and declares it with
                    // `carried_record`, which the zome verifies (action-hash
                    // binding, author signature, entry↔action binding) before
                    // acceptance. Evidence, not authority.
                    let routed_to_adopt = timeout_should_route_to_adopt(
                        backpressure,
                        peer_head_hints.contains_key(&id),
                    );
                    if routed_to_adopt {
                        // The conductor never answered for this id — absence was NOT
                        // observed. `head: None` maps to `LocalResolve::unresolved()`
                        // (`Answer::Unreachable`), which says exactly that.
                        adopt_candidates.push(AdoptCandidate {
                            id: id.clone(),
                            head: None,
                        });
                    }
                    let reason_label = failure_reason.map_or("none", |r| r.label());
                    if backpressure {
                        // BACK TO PENDING: deliberately NO `mark_failed`. The id
                        // stays in `pending`, so `caught_up` stays honestly false
                        // and the next sweep asks again on a clean budget.
                        tracing::warn!(
                            content_id = %id, reason = reason_label, routed_to_adopt,
                            "projection-reconcile[content]: batch reported CONDUCTOR BACKPRESSURE \
                             for this id — returned to pending, NOT marked failed (a saturated \
                             read pool is not evidence about the id)"
                        );
                        crate::metrics::inc_projection_heal_outcome(
                            "content",
                            HealOutcomeKind::TimeoutExhausted.label(),
                        );
                    } else {
                        tracing::warn!(
                            content_id = %id, reason = reason_label, routed_to_adopt,
                            "projection-reconcile[content]: batch reported a DETERMINISTIC per-id \
                             failure; retry next sweep"
                        );
                        tracker.mark_failed(&id);
                        crate::metrics::inc_projection_heal_outcome(
                            "content",
                            HealOutcomeKind::Failed.label(),
                        );
                    }
                }
            }
        }

        // STOP REASON. A SHARED failure means the coordinator stopped admitting
        // because the conductor is struggling; asking it for the next chunk
        // would be the hammering the whole contract revision exists to prevent.
        // A budget/ceiling stop is NOT a failure — it is the deadline working,
        // and the leg carries on.
        if stopped_shared {
            tracing::warn!(
                target: "elohim_storage::projection_reconcile",
                healed,
                batch_calls,
                batch_unattempted,
                "projection-reconcile[content]: batch stopped on a SHARED conductor failure — \
                 shedding the rest of the leg, every unanswered id stays pending"
            );
            break;
        }

        // Per-leg budget: yield so the leg recycles next sweep (see `heal_rea`).
        if leg_start.elapsed() >= pacing.content_leg_budget {
            tracing::info!(
                target: "elohim_storage::projection_reconcile",
                budget_secs = pacing.content_leg_budget.as_secs(),
                healed,
                fanout,
                batch_size,
                to_resolve = to_resolve.len(),
                replayed = replayed.len(),
                "projection-reconcile[content]: heal hit leg budget — yielding, remaining gaps resume next sweep"
            );
            break;
        }

        // Unresponsive-conductor circuit: shed the rest of the leg rather than
        // stack more abandoned-but-still-executing calls on it (see `HealCircuit`).
        if circuit.is_open() {
            tracing::warn!(
                target: "elohim_storage::projection_reconcile",
                consecutive_timeouts = circuit.consecutive_timeouts(),
                healed,
                fanout,
                "projection-reconcile[content]: OPENED the unresponsive-conductor circuit — shedding the rest of the leg, remaining gaps resume next sweep"
            );
            break;
        }
    }

    // DRAIN-LEVER LEDGER LINE. `to_resolve` vs `replayed` is the split that makes
    // lever 2 checkable rather than asserted: `replayed` RISING while the
    // `missing` outcome series FALLS is the reclaimed round-trips, and `fanout`
    // beside them says how many of `to_resolve` the leg could pay for at once.
    tracing::info!(
        target: "elohim_storage::projection_reconcile",
        healed,
        conductor_missing,
        fanout,
        batch_size,
        batch_calls,
        batch_unattempted,
        to_resolve = to_resolve.len(),
        replayed = replayed.len(),
        replay_window_secs = replay_window.as_secs(),
        backoff_tracked = crate::services::heal_backoff::tracked(),
        "projection-reconcile[content]: heal leg finished (to_resolve = ids that cost a \
         conductor round-trip this sweep; replayed = ids whose known conductor-missing answer \
         was reused instead, still enqueued and still probed by the adopt arm)"
    );

    // END-OF-ARM caught_up (mirrors `heal_rea`). `GapTracker::caught_up`
    // DEFAULTS to false and `enqueue_missing` only ever sets it false — nothing
    // else in the machine ever flips it true. An arm that never calls this
    // publishes a structurally-false bit, which `fold_arm_counts` then ANDs into
    // a permanently-false sweep `caught_up`: `/health`'s `p2p.caughtUp` could
    // never read true again, and the a2o head-convergence scenario that asserts
    // it would be unpassable by construction. The fold made an omission that was
    // previously harmless (only REA was published) load-bearing.
    tracker.update_caught_up();
    ContentHealOutcome {
        healed,
        conductor_missing,
        ghost_candidates,
        ghost_replayed,
        adopt_candidates,
    }
}

/// One id handed to [`adopt_deferred_heads`], carrying the own-conductor answer
/// the heal leg ALREADY paid for.
///
/// Carrying it is not an optimisation — it is what makes `AdoptLocal` reachable
/// from the adopt arm. This list previously held bare ids and the arm asserted
/// an observed absence for every one of them, so `conductor_canonical` was
/// hard-wired false and a DHT-ELECTED canonical head could never be adopted here
/// no matter what the conductor had just said.
#[derive(Debug, Clone)]
struct AdoptCandidate {
    id: String,
    /// `Some` when the conductor answered (canonical or fallback); `None` when
    /// it timed out or reported nothing — mapped to
    /// `LocalResolve::unresolved()` (`Answer::Unreachable`), which states
    /// "absence was not observed" rather than asserting it.
    head: Option<crate::services::conductor_writes::ContentHeadWire>,
}

/// THE TRUST-GRADIENT SCORE for one eligible candidate (2026-08-09, B2a) — the
/// zero-load throughput lever: reordering WHO fills the eligible class's slots
/// spends no extra conductor round-trip, unlike widening the class itself.
///
/// Returns `(best_carried_share, alternates_len)`: the best carried-share
/// [`crate::services::advertiser_health`] has recorded for any of this
/// candidate's couriers — the peer that advertised its declaration
/// (`PeerHeadHint::peer_id`) plus the alternates the harvest retained for it
/// (`PeerHeadHint::alternates`) — and the alternates count, used only as a
/// tiebreak (courier PLURALITY, not health) below.
///
/// A courier this node has never asked for bytes scores at
/// [`crate::services::advertiser_health::UNTRACKED_PRIOR`] (0.5) — unproven,
/// not proven-bad, the same prior `advertiser_health::choose`/`rank` give an
/// untracked peer when picking WHICH peer to ask. A candidate with no hint at
/// all (conductor-missing, never advertised) scores at the same floor: it
/// carries no evidence either way, which is exactly the "unproven" case the
/// prior exists for. This is why a hinted candidate whose courier has an
/// actual carried-share ABOVE 0.5 outranks one with no hint, while a courier
/// whose carried-share sits BELOW 0.5 (a proven-starved peer) still loses to
/// an unhinted candidate — the score is honest either direction, never a
/// thumb on the scale for merely having a hint.
fn eligible_trust_score(
    candidate: &AdoptCandidate,
    hints: &crate::services::head_adoption::PeerHeadHints,
) -> (f64, usize) {
    use crate::services::advertiser_health::{health, UNTRACKED_PRIOR};

    let Some(hint) = hints.get(&candidate.id) else {
        return (UNTRACKED_PRIOR, 0);
    };
    let mut best = health(&hint.peer_id)
        .and_then(|h| h.carried_share())
        .unwrap_or(UNTRACKED_PRIOR);
    for alternate in &hint.alternates {
        let score = health(alternate)
            .and_then(|h| h.carried_share())
            .unwrap_or(UNTRACKED_PRIOR);
        if score > best {
            best = score;
        }
    }
    (best, hint.alternates.len())
}

/// Order the ELIGIBLE class (never the deferred one — see
/// [`compose_adopt_slice`], which this feeds and which is left untouched) by
/// descending [`eligible_trust_score`], tiebreaking on courier plurality
/// (`alternates.len()`), tiebreaking AGAIN on stable FIFO — the order
/// `candidates.iter().partition` produced, which `Vec::sort_by`'s stability
/// preserves for any pair that ties on both keys.
///
/// PURE — no clock, no ledger, no conductor call — because the whole point of
/// this lever is that it costs NOTHING extra per sweep: the eligible class is
/// already fully known before this runs, so reordering it only changes WHICH
/// candidate reaches the front of the fixed-cap slice
/// [`compose_adopt_slice`] composes, never how many round-trips the sweep
/// spends. This is what makes it the "zero-load lever" the trust-gradient
/// design names it.
///
/// **Never crosses the class boundary.** This function receives and returns
/// only the eligible `Vec` — the deferred class (backed-off ids) is never
/// passed in and cannot appear in the output, so the F-B priority partition
/// (contestable candidates in front, backed-off ones on the reserved tail) is
/// exactly as untouched as [`compose_adopt_slice`]'s doc-comment already
/// promises. Three properties, each pinned by a test:
///
/// 1. **A health-ranked candidate precedes an unproven-prior one**
///    (`tests::a_health_ranked_candidate_precedes_an_unproven_prior_candidate`).
/// 2. **A tie in health breaks on courier plurality**
///    (`tests::a_tie_in_health_breaks_on_courier_plurality`).
/// 3. **Ordering the eligible class never promotes a candidate across classes**
///    (`tests::ordering_the_eligible_class_never_promotes_a_candidate_across_classes`).
fn order_eligible_by_trust_gradient<'a>(
    mut eligible: Vec<&'a AdoptCandidate>,
    hints: &crate::services::head_adoption::PeerHeadHints,
) -> Vec<&'a AdoptCandidate> {
    eligible.sort_by(|a, b| {
        let (score_a, alts_a) = eligible_trust_score(a, hints);
        let (score_b, alts_b) = eligible_trust_score(b, hints);
        // Descending score, then descending courier plurality; `sort_by` is
        // STABLE, so a tie on both keys keeps the original (FIFO) order — the
        // third rung of the ordering promise, free of charge.
        score_b
            .total_cmp(&score_a)
            .then_with(|| alts_b.cmp(&alts_a))
    });
    eligible
}

/// Compose one sweep's bounded slice from the two priority classes, reserving a
/// TAIL of the cap for backoff-deferred candidates.
///
/// Pure and total — no clock, no ledger, no conductor — so the reservation
/// arithmetic is testable without a sweep. The eligible class keeps its
/// precedence (it occupies the whole front of the slice); the deferred class
/// keeps a floor. The forcing incident and the narrative live on
/// [`adopt_deferred_heads`] (the "F-B: the throughput lever" section).
///
/// ```text
/// reserve      = (cap / 4).min(deferred.len())
/// eligible_cap = cap - reserve
/// slice        = eligible[..eligible_cap] ++ deferred, truncated to cap
/// ```
///
/// Three properties, each pinned by a test:
///
/// 1. **Nothing changes when the cap is not binding.** With
///    `eligible.len() <= cap - reserve`, `take(eligible_cap)` is a no-op and the
///    result is byte-for-byte the pre-2026-08-03 `eligible ++ deferred` slice
///    (`a_short_eligible_class_composes_exactly_as_it_did_before_the_reservation`).
/// 2. **The deferred class cannot be truncated to nothing.** Once eligible would
///    fill the cap, exactly `reserve` deferred candidates ride the tail
///    (`a_binding_cap_still_reserves_a_tail_for_the_deferred_class`).
/// 3. **An empty deferred class costs the eligible class nothing.** `reserve`
///    is `min`'d against `deferred.len()`, so it is 0 and the eligible class
///    gets the full cap
///    (`an_empty_deferred_class_gives_the_full_cap_to_eligible_candidates`).
///
/// Why a quarter: the deferred class is de-prioritised because its CONTEST
/// cannot mint, not because it has nothing to do — its `try_obey_visible_election`
/// probe is the only arm that converges the conductor-missing class. A quarter
/// keeps three-quarters of every sweep on ids that can actually mint while
/// guaranteeing the obey probe keeps running on the class that needs it. It is a
/// FLOOR for the deferred class, never a quota against the eligible one: when
/// eligible is short, deferred takes the whole remainder as before.
///
/// **Bounded-work (C6a) is unchanged.** The slice is still exactly `cap`
/// ([`WITNESS_MAX_PER_TICK`]) candidates; the concurrency bound is still
/// `adopt_contest_fanout`; and [`WITNESS_SWEEP_BUDGET`] (120s wall clock)
/// remains authoritative over both. This re-orders WHICH ids fill a fixed slice
/// — it never widens it.
///
/// Returns `(slice, deferred_in_slice)`. The second value is reported on the
/// sweep log beside `backoff_deferred`, because the truncation this function
/// cures was invisible precisely while the log said how many were deferred but
/// not how many of those actually made the slice. It is returned rather than
/// recomputed at the call site on purpose: a caller re-deriving it from the same
/// `reserve` formula would be a mirror of this function, not an independent
/// check of it.
fn compose_adopt_slice<'a, T>(
    eligible: Vec<&'a T>,
    deferred: Vec<&'a T>,
    cap: usize,
) -> (Vec<&'a T>, usize) {
    // A quarter of the slice, and never more deferred entries than exist —
    // so an empty deferred class reserves nothing at all.
    let reserve = (cap / 4).min(deferred.len());
    let eligible_cap = cap.saturating_sub(reserve);
    let eligible_taken = eligible.len().min(eligible_cap);
    let work: Vec<&'a T> = eligible
        .into_iter()
        .take(eligible_cap)
        .chain(deferred)
        .take(cap)
        .collect();
    let deferred_in_slice = work.len() - eligible_taken;
    (work, deferred_in_slice)
}

/// Run the adopt-before-author pre-flight over ids whose `GapFill` was refused by
/// [`gapfill_would_self_elect`].
///
/// These rows are NOT reachable by either witness sweep — they are anchored (so
/// the re-anchor sweep skips them) and conductor-resolvable (so the ghost sweep
/// skips them). Without this arm, refusing the GapFill would only convert a
/// terminal wrong answer into a terminal absent one. This is what actually
/// converges them.
///
/// PROVENANCE (was a CONTRACT DEVIATION until 2026-08-02) — `candidates` carries
/// TWO provenances, and each now names itself in the shared C4 vocabulary
/// instead of sharing one stand-in variant:
///
/// 1. GAPFILL-REFUSED (the original): the own conductor DID answer, but with a
///    non-canonical fallback, so there is no canonical head to adopt locally —
///    `LocalResolve::observed(..)` (`Answer::Absent` when the head is `None`).
///    The decision rule then sees `(canonical=false, peer=true, local=None)` →
///    `AdoptPeer`.
/// 2. TIMEOUT-ROUTED (2026-07-29, [`timeout_should_route_to_adopt`]): the
///    conductor did NOT answer. Absence was not observed, only unestablished —
///    `LocalResolve::unresolved()` (`Answer::Unreachable`). No stand-in, no
///    borrowed meaning.
///
/// Both are safe because both can only ever FORECLOSE the `AdoptLocal` arm,
/// never assert absence: both provenances are gated on a peer hint existing, so
/// the reachable verdicts are `AdoptPeer` / `Hold`. Preserve that. An arm that
/// must act on "the conductor observed nothing" now matches
/// `LocalResolve::Resolved(Answer::Absent)` directly — the distinction is a
/// type, not a comment.
///
/// Never authors. An `Author` verdict here means the peer's head could not be
/// declared this sweep (no usable carried record yet); the row keeps its
/// non-declaring anchor and the next sweep retries. `AuthorThenAdopt` is
/// EXPECTED for a timeout-routed candidate (we never confirmed a local chain)
/// and remains a no-op — never a licence to re-author outside the guarded
/// sweeps.
///
/// # F-B: the throughput lever (2026-08-02)
///
/// RCA v3 proved this arm STRUCTURALLY correct but RATE-bound: ~90 elections
/// minted against ~11k contested ids in the first live hour. Two things were
/// spending the budget without producing candidates, and F-B fixes both here.
///
/// **The budget, stated exactly.** [`WITNESS_MAX_PER_TICK`] (200) candidates,
/// [`WITNESS_ITEM_DELAY`] (25ms) between items, [`WITNESS_SWEEP_BUDGET`] (120s)
/// wall clock, on the ~300s reconcile cadence. Sequentially, at the observed
/// ~0.4s per fast-failing contest, 120s buys ~280 attempt-slots — so the WALL
/// CLOCK, not the 200 cap, was binding, and a productive contest (fetch +
/// declare, seconds not milliseconds) crowded out several more.
///
/// **Lever 1 — priority, not exclusion.** Candidates whose contest is a known
/// predictable failure (`services::contest_backoff`) are moved BEHIND the
/// eligible ones rather than dropped from the slice. Dropping them would be
/// wrong: a conductor-missing candidate's `try_obey_visible_election` probe —
/// wave 5's cure, and the ONLY arm that converges that class once a
/// chain-holding peer supplies an election — runs before the contest arm and
/// must keep running. Re-ordering starves nothing (the backoff expires, and the
/// same rows are re-discovered every sweep) while guaranteeing a contestable id
/// is never displaced by one that provably cannot mint.
///
/// **Lever 1's tail reservation (2026-08-03).** Re-ordering alone kept that
/// promise only while the sweep was cap-bound by nothing: on a high-volume pod
/// the live shape was `candidates: 395, attempted: 200, backoff_deferred: 134`
/// — with 261 eligible ids in front, `.take(200)` truncated ALL 134 deferred
/// ones off the end. "Priority, not exclusion" had silently become exclusion for
/// the entire backoff window, and the excluded class is exactly the one the obey
/// probe exists to serve. [`compose_adopt_slice`] therefore reserves a TAIL of
/// the cap for deferred candidates — `(cap / 4).min(deferred.len())`, so a
/// quarter of the slice at most, and nothing at all when there is nothing
/// deferred. A backed-off id keeps its obey probe during the window it is
/// de-prioritised for the contest arm, which is the distinction the F-B lever
/// claimed from the start.
///
/// **Lever 2 — bounded fan-out.** Candidates are processed with at most
/// [`crate::config::adopt_contest_fanout`] (default 6, lowered from 8
/// 2026-08-09 B2b to hold the courier-ladder write-guard invariant — see
/// `crate::config::assert_courier_ladder_budget`) in flight. The 25ms
/// spacing is kept INSIDE each concurrent task, so a fan-out of 1 reproduces the
/// old sequential sweep exactly — the knob is its own OFF switch. The
/// concurrency bound, not the spacing, is now the throttle that matters, and it
/// is the more honest one: spacing capped the *rate* at 40/s while the conductor
/// only ever saw ONE concurrent call, whereas this bounds what the conductor
/// actually experiences (≤ 8 concurrent zome calls, well under its pool).
///
/// **The wall-clock budget stays authoritative.** The whole fan-out runs inside
/// the same `tokio::time::timeout`; on elapse every in-flight future is dropped
/// (cancelling its conductor call) and the sweep resumes next tick. Partial
/// progress is reported because the counters are atomics outside the cancelled
/// future — a budget-elapsed sweep is now as legible as a completed one, on
/// `elohim_content_adopt_sweep_total{outcome}`.
///
/// **Expected effect.** ~8× the attempts per sweep, with the wasted share of
/// those attempts falling as the backoff fills. See the convergence arithmetic
/// in the [`crate::services::head_adoption`] module doc.
///
/// # L1: the TWO-PHASE restructure (2026-08-08)
///
/// Every candidate whose own-conductor answer was absent used to spend ONE
/// conductor round-trip on its own `resolve_canonical_election` probe inside
/// `try_adopt_canonical_head`. On a 200-candidate slice that is 200 round-trips
/// before any declare happens, and the live failure split
/// (`no_local_chain: 887/891`) says the probes were consuming the slots.
///
/// Phase 1 now asks for EVERY probe-eligible id's election in 2–4 BATCHED
/// round-trips; phase 2 runs the same per-item loop it always ran, handed the
/// answer instead of buying it. **The cap stays 200 and
/// [`compose_adopt_slice`] is untouched** — this collapses round-trips, it does
/// not widen the slice.
///
/// An id the batch never answered for (`unattempted`, or behind a shared
/// backpressure stop) gets [`ElectionResolve::unresolved`], which routes
/// EXACTLY as the old single-id `Err` arm did: fall through to the normal
/// decision, retry next sweep. Nothing is held on a non-answer.
async fn adopt_deferred_heads(
    hc: &Arc<HcClient>,
    pool: &DbPool,
    candidates: &[AdoptCandidate],
    adopt: &crate::services::head_adoption::AdoptContext<'_>,
    pacing: &HealPacing,
    resolver: &dyn crate::services::head_batch_resolver::HeadBatchResolver,
    trust: &crate::trust::TrustGradient<'_>,
) {
    use futures::stream::StreamExt as _;
    use std::sync::atomic::{AtomicUsize, Ordering};

    if candidates.is_empty() {
        return;
    }
    let app_ctx = crate::db::AppContext::default_lamad();
    let total = candidates.len();
    let fanout = crate::config::adopt_contest_fanout();
    // Per-CLASS windows: the evidence-absent class (the advertiser stated it
    // holds no record) waits on a slower clock than the ordinary no-chain one.
    // Both remain DEFERRALS — a long-window id is de-prioritised into the
    // reserved tail below, never dropped from the slice.
    let backoff_windows = crate::services::contest_backoff::BackoffWindows::from_config();

    // PRIORITY PARTITION. `partition` yields (matching, non-matching), so
    // `deferred` are the backed-off ids and `eligible` the rest. Nothing is
    // dropped — see the F-B note above on why exclusion would break the
    // election-obey arm.
    let (deferred, eligible): (Vec<&AdoptCandidate>, Vec<&AdoptCandidate>) =
        candidates.iter().partition(|c| {
            crate::services::contest_backoff::skip_class(&c.id, backoff_windows).is_some()
        });
    let deferred_count = deferred.len();
    // TRUST-GRADIENT ORDERING (B2a, zero-load lever): within the eligible class
    // ONLY, pull candidates whose couriers have actually carried bytes ahead of
    // ones with no such evidence — pure re-ordering of a class already fully
    // known, so it spends no extra conductor round-trip. Never touches
    // `deferred`; see `order_eligible_by_trust_gradient`'s doc for why the class
    // boundary cannot move.
    let eligible = order_eligible_by_trust_gradient(eligible, adopt.hints);
    // bounded-work: the per-tick slice is exactly WITNESS_MAX_PER_TICK (200)
    // candidates; the concurrency bound is `fanout`; the wall-clock budget is
    // WITNESS_SWEEP_BUDGET (120s) and remains authoritative over both.
    // `compose_adopt_slice` reserves a tail of that same fixed slice for the
    // deferred class so re-ordering cannot decay into exclusion when the cap
    // binds — it changes WHICH ids fill the slice, never how big it is.
    let (work, deferred_attempted) =
        compose_adopt_slice(eligible, deferred, pacing.witness_max_per_tick as usize);
    let attempted = work.len();

    // ── TRUST PRICING (Q7) ───────────────────────────────────────────────────
    //
    // ONE local SQL read for the whole slice, and only under a declared
    // Simulacra grant — pricing must never itself cost a round-trip, or it
    // cannot pay for the ones it removes. Everywhere else this is a pure fold
    // that answers `FullChain` for every id, so the two skips below are
    // structurally unreachable and the sweep is byte-for-byte what it was.
    let priced_ids: Vec<String> = work.iter().map(|c| c.id.clone()).collect();
    let pricing = crate::trust::price_adopt_slice(pool, &app_ctx, &priced_ids, adopt.hints, trust);

    // ── PHASE 1: BATCH-PROBE THE ELECTIONS ───────────────────────────────────
    //
    // Only ids whose own-conductor head answer was ABSENT can be served by the
    // obey arm (`head_adoption::should_probe_election`), so only those are
    // asked. Scoping the probe here rather than inside the per-item loop is the
    // whole round-trip collapse: 200 probes become 2–4 calls.
    //
    // SKIP-POINT 1 (Q7), priced `AcceptWithProvenance`: an id the pricer
    // accepted is one whose local row declares NOTHING while a peer advertises
    // a declaration — the `AdoptPeer` corner of `decide_head_action`, which is
    // reached whether or not an election is visible. Probing its election
    // therefore buys a conductor round-trip whose answer the declared grant has
    // already decided not to re-derive. The id's `ElectionResolve` becomes
    // `unresolved()`, which is the SAME routing a never-answered batch id gets
    // (`election_resolve_for`) — the obey arm falls through and the decision
    // rule runs, so nothing is claimed and nothing is held.
    //
    // Note what is NOT skipped: an accepted id still pays the own-conductor
    // HEAD resolve the heal leg already made (it is what built the candidate),
    // and still pays the declare. Only the EVIDENCE probe goes.
    let probe_ids: Vec<String> = work
        .iter()
        .filter(|c| {
            should_batch_probe_election(c.head.is_some(), pricing.accepts_with_provenance(&c.id))
        })
        .map(|c| c.id.clone())
        .collect();
    let election_probes_skipped = work
        .iter()
        .filter(|c| {
            crate::services::head_adoption::should_probe_election(c.head.is_some())
                && pricing.accepts_with_provenance(&c.id)
        })
        .count();
    let elections = batch_probe_elections(resolver, pacing, &probe_ids, "adopt-deferred").await;

    // Atomics, not locals: they live OUTSIDE the future the budget may cancel,
    // so a budget-elapsed sweep still reports what it managed to do.
    let adopted = AtomicUsize::new(0);
    let contested = AtomicUsize::new(0);
    let held = AtomicUsize::new(0);
    let retry = AtomicUsize::new(0);

    let app_ctx_ref = &app_ctx;
    let elections_ref = &elections;
    let pricing_ref = &pricing;
    let (adopted_ref, contested_ref, held_ref, retry_ref) = (&adopted, &contested, &held, &retry);

    let sweep = futures::stream::iter(work.iter().copied()).for_each_concurrent(
        fanout,
        |candidate| async move {
            let id = &candidate.id;
            // PROVENANCE-EXACT local resolve. The heal leg ALREADY paid the
            // conductor for these answers, so pass what it learned instead of
            // asserting a blanket observed-absence:
            //   - `observed(Some(head))` — the conductor answered. If that
            //     answer is CANONICAL the pre-flight can now take `AdoptLocal`,
            //     which was structurally unreachable from this arm while every
            //     candidate claimed observed-absence. That is the whole point:
            //     an elected head must be adoptable here.
            //   - `unresolved()` (`Answer::Unreachable`) — the conductor timed
            //     out or reported nothing. Absence was never observed; the
            //     answer state says so honestly.
            let local_resolve = match &candidate.head {
                Some(head) => crate::services::head_adoption::LocalResolve::observed(Some(head)),
                None => crate::services::head_adoption::LocalResolve::unresolved(),
            };
            // PHASE 2's half of the two-phase split: hand the pre-flight the
            // election phase 1 already paid for. `None` in the map means either
            // "this id was not probe-eligible" (the pre-flight will not consult
            // it) or "the batch never answered for it" — both correctly become
            // `unresolved()`, which is the old `Err` routing, never a claim.
            let election_resolve = election_resolve_for(elections_ref, id);
            // Q11 atomic timing budget: the whole per-candidate adopt/declare
            // decision — this is where the chain-head collision cost shows.
            let adopt_declare_started = std::time::Instant::now();
            let adopt_outcome = crate::chain_write_gate::as_writer(
                crate::chain_write_gate::WriterKind::SweepAdopt,
                crate::services::head_adoption::try_adopt_canonical_head(
                    hc,
                    pool,
                    app_ctx_ref,
                    id,
                    local_resolve,
                    election_resolve,
                    adopt,
                    // SKIP-POINT 2 (Q7) rides in here: an `AcceptWithProvenance`
                    // verdict tells the `AdoptPeer` arm to declare the advertised
                    // head without the per-id `ContentHeadRecord` verify RPC. The
                    // write path is unchanged either way.
                    pricing_ref.for_id(id),
                ),
            )
            .await;
            crate::metrics::observe_atom_duration(
                crate::metrics::ConvergenceAtom::AdoptDeclare,
                adopt_declare_started.elapsed(),
            );
            match adopt_outcome {
                crate::services::head_adoption::AdoptOutcome::Adopted => {
                    adopted_ref.fetch_add(1, Ordering::Relaxed);
                }
                crate::services::head_adoption::AdoptOutcome::Contested => {
                    contested_ref.fetch_add(1, Ordering::Relaxed);
                }
                crate::services::head_adoption::AdoptOutcome::Held => {
                    held_ref.fetch_add(1, Ordering::Relaxed);
                }
                // `AuthorUnbacked` needs an ANSWERED local absence, which this
                // arm never passes (`observed(Some)` / `unresolved()`); kept
                // with `Author` so the match stays total if that ever changes.
                crate::services::head_adoption::AdoptOutcome::Author
                | crate::services::head_adoption::AdoptOutcome::AuthorUnbacked => {
                    retry_ref.fetch_add(1, Ordering::Relaxed);
                }
                crate::services::head_adoption::AdoptOutcome::AuthorThenAdopt { .. } => {
                    retry_ref.fetch_add(1, Ordering::Relaxed);
                    tracing::warn!(
                        content_id = %id,
                        "projection-reconcile[adopt-deferred]: conductor reports no local chain \
                         for an id it just resolved — not authoring here; retried next sweep"
                    );
                }
            }
            // (The former 25ms per-item sleep lived here. It was 5s/tick of
            // pure sleep INSIDE a `for_each_concurrent`, which protected
            // nothing — the concurrency bound is and always was the throttle.
            // Deleted by L1; the closed-loop replacement is
            // `AdaptiveBatchBudget`, which reads the conductor's own queue-wait
            // rather than guessing a constant.)
        },
    );

    // TRUST-PRICING SWEEP SUMMARY (Q7). Emitted BEFORE the per-item sweep runs
    // (and therefore before the wall-clock budget can cut it short), because
    // the pricing is complete by this point and cost no conductor call — so a
    // budget-elapsed sweep still says exactly what it priced. `info!` (not
    // `warn!`) and only when a grant actually compressed something: a Bootstrap
    // fleet must not log a line per sweep saying nothing happened.
    if pricing.compressed_anything() {
        tracing::info!(
            target: "elohim_storage::projection_reconcile",
            scope = %pricing.scope,
            stage = ?pricing.stage,
            provenance = ?pricing.provenance,
            priced = attempted,
            accept_with_provenance = pricing.accept_with_provenance,
            delta_verify = pricing.delta_verify,
            full_chain = pricing.full_chain,
            unpriceable = pricing.unpriceable,
            election_probes_skipped,
            "projection-reconcile[adopt-deferred]: trust-priced this sweep's adopt slice — \
             accept_with_provenance candidates skip the per-id election probe and the peer \
             ContentHeadRecord verify RPC; the declare→stamp write path is unchanged \
             (canonical channels alone move declared heads)"
        );
    }

    let budget_elapsed = tokio::time::timeout(pacing.witness_sweep_budget, sweep)
        .await
        .is_err();
    crate::metrics::inc_adopt_sweep(if budget_elapsed {
        crate::metrics::AdoptSweepOutcome::BudgetElapsed
    } else {
        crate::metrics::AdoptSweepOutcome::Completed
    });

    let (adopted, contested, held, retry) = (
        adopted.load(Ordering::Relaxed),
        contested.load(Ordering::Relaxed),
        held.load(Ordering::Relaxed),
        retry.load(Ordering::Relaxed),
    );

    if budget_elapsed {
        tracing::warn!(
            target: "elohim_storage::projection_reconcile",
            budget_secs = pacing.witness_sweep_budget.as_secs(),
            candidates = total,
            attempted,
            fanout,
            election_probes = probe_ids.len(),
            backoff_deferred = deferred_count,
            backoff_deferred_in_slice = deferred_attempted,
            adopted,
            contested,
            held,
            retry,
            "projection-reconcile[adopt-deferred]: sweep exceeded wall-clock budget — \
             abandoned with partial progress, resumes next sweep"
        );
        return;
    }

    tracing::warn!(
        target: "elohim_storage::projection_reconcile",
        candidates = total,
        attempted,
        fanout,
        election_probes = probe_ids.len(),
        backoff_deferred = deferred_count,
        backoff_deferred_in_slice = deferred_attempted,
        adopted,
        contested,
        held,
        retry,
        "projection-reconcile[adopt-deferred]: adopted peer-declared heads, and contested \
         two-way declared ones by minting a canonical candidate for the DHT election \
         (backoff_deferred = candidates whose contest is a known predictable failure, moved \
         behind the contestable ones rather than dropped; backoff_deferred_in_slice = how many \
         of those actually rode the reserved tail this sweep — the field that makes \
         'priority, not exclusion' checkable instead of asserted)"
    );
}

/// SKIP-POINT 1 as a pure predicate (Q7): should phase 1 spend an election
/// probe on this candidate?
///
/// Two independent gates, ANDed:
///
/// 1. `head_adoption::should_probe_election` — the pre-existing scope rule
///    (only a candidate whose own conductor gave NO head answer can be served
///    by the obey arm). Unchanged, and still the outer gate.
/// 2. NOT priced `AcceptWithProvenance` — the declared grant has decided not to
///    re-derive an election for a candidate whose advertised declaration is
///    directly adoptable.
///
/// Pure + total, matching the sibling routing predicates in this file
/// (`gapfill_would_self_elect`, `should_probe_election`), because the scope rule
/// is the part worth testing without a conductor.
///
/// **Contract tests:** [`tests::an_accepted_candidate_skips_its_election_probe`],
/// [`tests::pricing_never_widens_the_probe_scope`].
fn should_batch_probe_election(head_answer_present: bool, accepts_with_provenance: bool) -> bool {
    crate::services::head_adoption::should_probe_election(head_answer_present)
        && !accepts_with_provenance
}

/// PHASE 1 of the two-phase head-plane arms: resolve every probe-eligible id's
/// DHT election in BATCHES instead of one round-trip per candidate.
///
/// SHARED by both arms that spend elections — [`adopt_deferred_heads`] (the
/// arm-4 adopt slice) and [`witness_ghost_anchors`] (the ghost tick). `arm` is
/// the log discriminator ONLY; the metric label is the extern's
/// ([`HEAD_BATCH_EXTERN_ELECTIONS`]), which is correctly shared because it is
/// the same conductor extern with the same AIMD budget behind it.
///
/// Returns `id -> Option<election>` where:
///
/// - `Some(Some(e))` — the conductor answered and an election is visible;
/// - `Some(None)` — the conductor answered and there is NO election (the honest
///   observed absence, identical to the single-id `Ok(None)`);
/// - **absent from the map** — no answer for that id (`unattempted`, a
///   per-item failure, or a call-level failure). The caller turns this into
///   [`crate::services::head_adoption::ElectionResolve::unresolved`], which is
///   the single-id `Err` routing exactly: fall through, retry next sweep.
///
/// A call-level failure is not fatal to the arm and is not a claim about
/// anything: the whole chunk simply produces no entries, so those candidates run
/// their ordinary decision with no election in hand — precisely what they did
/// before this arm could see elections at all.
async fn batch_probe_elections(
    resolver: &dyn crate::services::head_batch_resolver::HeadBatchResolver,
    pacing: &HealPacing,
    ids: &[String],
    arm: &str,
) -> std::collections::HashMap<
    String,
    Option<crate::services::conductor_writes::CanonicalElectionWire>,
> {
    use futures::stream::StreamExt as _;
    let mut out = std::collections::HashMap::new();
    if ids.is_empty() {
        return out;
    }
    let batch_size = head_batch_budget_current();
    crate::metrics::set_head_batch_size(HEAD_BATCH_EXTERN_ELECTIONS, batch_size);
    let chunks: Vec<Vec<String>> = ids
        .chunks(batch_size.max(1))
        .map(<[String]>::to_vec)
        .collect();
    // SAME fan-out ceiling as arm 2 (2, not the single-id 8): each call now
    // carries up to `batch_size` ids, so the conductor's concurrent load must
    // come DOWN as the per-call payload goes up.
    let probes = resolve_pipeline(&chunks, pacing.head_batch_fanout, |chunk| {
        call_with_retry(pacing, move || {
            resolver.resolve_elections(chunk, pacing.batch_extern_budget)
        })
    });
    futures::pin_mut!(probes);
    while let Some((chunk, attempt)) = probes.next().await {
        match attempt.result {
            Ok(resolution) => {
                head_batch_budget_observe(resolution.admission_wait, resolution.unattempted.len());
                crate::metrics::observe_head_batch_call(
                    HEAD_BATCH_EXTERN_ELECTIONS,
                    if resolution.via_single_id_fallback {
                        "fallback"
                    } else {
                        "answered"
                    },
                    chunk.len(),
                    resolution.queue_wait,
                );
                // Q11 atomic timing budget: same derivation as the heads sweep
                // — one id's share of this call's in-wasm `elapsed_ms`.
                if !chunk.is_empty() {
                    crate::metrics::observe_atom_duration_ms(
                        crate::metrics::ConvergenceAtom::HeadBatchPerId,
                        f64::from(resolution.elapsed_ms) / chunk.len() as f64,
                    );
                }
                crate::metrics::add_head_batch_unattempted(
                    HEAD_BATCH_EXTERN_ELECTIONS,
                    resolution.stop_reason.as_ref().map_or(
                        "none",
                        crate::services::conductor_writes::BatchStopReason::label,
                    ),
                    resolution.unattempted.len(),
                );
                let stopped_shared = matches!(
                    resolution.stop_reason,
                    Some(crate::services::conductor_writes::BatchStopReason::SharedFailure(_))
                );
                for item in resolution.items {
                    match item.answer {
                        seam_contracts::Answer::Present(e) => {
                            out.insert(item.id, Some(e));
                        }
                        seam_contracts::Answer::Absent => {
                            out.insert(item.id, None);
                        }
                        // NO ENTRY: a per-item failure establishes nothing.
                        seam_contracts::Answer::Unreachable => {}
                    }
                }
                if stopped_shared {
                    tracing::warn!(
                        target: "elohim_storage::projection_reconcile",
                        probed = out.len(),
                        "projection-reconcile[{arm}]: election batch stopped on a \
                         SHARED conductor failure — the remaining candidates run without an \
                         election in hand (their pre-flight is unchanged), retried next sweep"
                    );
                    break;
                }
            }
            Err(e) => {
                // Same silent arm as the heads sweep — back off on the evidence.
                head_batch_budget_penalize();
                crate::metrics::observe_head_batch_call(
                    HEAD_BATCH_EXTERN_ELECTIONS,
                    "call_failed",
                    chunk.len(),
                    Duration::ZERO,
                );
                tracing::warn!(
                    target: "elohim_storage::projection_reconcile",
                    error = %e,
                    ids = chunk.len(),
                    "projection-reconcile[{arm}]: election batch failed at the CALL \
                     level — those candidates run with no election in hand (never a claim of \
                     absence), retried next sweep"
                );
                break;
            }
        }
    }
    out
}

/// The ONE place a [`batch_probe_elections`] answer map is turned into an
/// [`crate::services::head_adoption::ElectionResolve`].
///
/// Shared by BOTH phase-2 loops ([`adopt_deferred_heads`] and
/// [`witness_ghost_anchors`]) so the three states cannot drift apart between the
/// arms — the drift that would matter most is the third one, where a
/// never-answered id must stay `unresolved()` (the old single-id `Err` routing)
/// and must never become an observed absence.
fn election_resolve_for<'a>(
    elections: &'a std::collections::HashMap<
        String,
        Option<crate::services::conductor_writes::CanonicalElectionWire>,
    >,
    id: &str,
) -> crate::services::head_adoption::ElectionResolve<'a> {
    match elections.get(id) {
        Some(Some(e)) => crate::services::head_adoption::ElectionResolve::observed(Some(e)),
        Some(None) => crate::services::head_adoption::ElectionResolve::observed(None),
        // NO ENTRY: either the id was never probe-eligible (the pre-flight will
        // not consult it) or the batch never answered for it (`unattempted`, a
        // per-item failure, or a shared/call-level stop). Both correctly become
        // `unresolved()` — never a claim, always a retry next sweep.
        None => crate::services::head_adoption::ElectionResolve::unresolved(),
    }
}

/// Project ONE conductor-resolved content HEAD into local SQL via the VERIFIED
/// stamp path. Row content comes exclusively from the own conductor's resolved
/// [`ContentHeadWire`]; the field mapping mirrors the `ContentCommitted` signal
/// arm (`rea_projection.rs`). Returns `stamp_declared_head`'s bool (false ⇒ no
/// local row to stamp).
pub(crate) fn project_authenticated_content_head(
    head: &crate::services::conductor_writes::ContentHeadWire,
    pool: &DbPool,
    app_ctx: &crate::db::AppContext,
) -> Result<crate::db::content_diesel::StampOutcome, crate::error::StorageError> {
    let c = &head.content;
    // u64 → i32 saturating cast — identical to the ContentCommitted arm.
    let size_i32 = c
        .content_size_bytes
        .map(|n| i32::try_from(n).unwrap_or(i32::MAX));
    let mut conn = pool
        .get()
        .map_err(|e| crate::error::StorageError::Internal(format!("pool: {e}")))?;
    // SLICE 2 — a slug bound to a release channel is elected by that channel:
    // its serving pointer is the `AppBundleVehicle`'s to write. While the
    // incoming record still names the same channel, this stamp would only put
    // the slug's OWN (pre-release) bytes back, so it is skipped — reported as
    // `SkippedDeclared`, "a declaration elsewhere owns this row". A record that
    // UNBINDS (or rebinds) the slug proceeds, so the slug can leave the channel
    // through the same notarized path it joined by. A binding this read cannot
    // see degrades to the pre-slice behaviour (the stamp proceeds).
    let local_channel =
        crate::services::head_adoption::row_release_channel(&mut conn, app_ctx, &c.id)
            .ok()
            .flatten();
    if crate::services::head_adoption::release_channel_owns_serving(
        local_channel.as_deref(),
        Some(c.metadata_json.as_str()),
    ) {
        tracing::debug!(
            content_id = %c.id,
            channel = ?local_channel,
            "projection reconcile: stamp skipped — the slug's release channel owns its serving \
             pointer"
        );
        return Ok(crate::db::content_diesel::StampOutcome::SkippedDeclared);
    }
    // RC-4 non-narrowing reach guard: heal converges the HEAD, it must never
    // relitigate REACH. A conductor answer carrying a scoped reach over a
    // local row that already holds a distribution-safe one would permanently
    // evict the row from `list_content_anchor_inventory` (which filters on
    // `DISTRIBUTION_SAFE_REACH`) while `content_ids_present` still sees it
    // locally — permanent AnchorGap churn (the likely matthew/jessica
    // local_total deficit). The canonical `ContentUpdated` projection path
    // owns legitimate narrowing; this heal path only fills the OTHER patch
    // fields when it detects one. A read failure degrades to the pre-cure
    // behaviour (patch proceeds) — conservative in the sense that it never
    // GUESSES a narrowing risk it cannot prove.
    let local_reach = crate::db::content_diesel::reach_for(&mut conn, app_ctx, &c.id)
        .ok()
        .flatten();
    let reach_patch = if reach_patch_would_narrow(local_reach.as_deref(), &c.reach) {
        crate::metrics::inc_projection_reconcile_reach_narrowed(
            local_reach.as_deref().unwrap_or(""),
            &c.reach,
        );
        None
    } else {
        Some(c.reach.clone())
    };
    let patch = crate::db::content_diesel::ContentProjectionPatch {
        blob_cid: c.blob_cid.clone(),
        content_size_bytes: size_i32,
        title: Some(c.title.clone()),
        description: Some(c.description.clone()),
        content_type: Some(c.content_type.clone()),
        content_format: Some(c.content_format.clone()),
        reach: reach_patch,
        metadata_json: Some(c.metadata_json.clone()),
        ..Default::default()
    }
    // The conductor authenticated this head's entry; its body, tags and
    // authored edges are the version's (content-body-travels, F16, F17).
    // Never sourced from sync docs.
    .carry_verified_version(
        &c.id,
        &c.content,
        c.blob_cid.as_deref(),
        &c.tags,
        &c.metadata_json,
    );
    // Canonical-aware stamp mode: a CANONICAL answer (the conductor verified
    // the cross-root canonical record) may fill an undeclared row, refresh the
    // same head, or MOVE a declared row FORWARD (provably newer declared_at) —
    // this is exactly how a peer converges when the canonical link gossips in
    // between deploys. It must NOT move a declared row otherwise: a conductor
    // that has not yet integrated a newer canonical link answers with the OLD
    // canonical record — canonical, yet stale — and an unconditional Declare
    // stamp moved the head BACKWARDS (live regression 2026-07-12,
    // elohim-host-landing). A FALLBACK answer (cold conductor, root-author
    // election) may only FILL an undeclared row — never resurrect a
    // superseded head over an adopted canonical one.
    if head.canonical {
        // The own conductor resolved this exact action as the id's canonical
        // head (every caller hands this function its OWN conductor's answer —
        // see the doc above), which is the observation `dht_anchor_state =
        // live` records. The verdict rides the stamp's transaction, on a fill,
        // a forward move and a same-head refresh alike — the last is what
        // retires `unverified` from rows adopted before the verdict was carried.
        return crate::db::content_diesel::stamp_own_conductor_canonical_head(
            &mut conn,
            app_ctx,
            &c.id,
            head.head_action_hash.as_str(),
            Some(head.declared_at),
            Some(patch),
            // The DHT ELECTION behind a canonical answer — the winning declaration
            // link's notarized timestamp and tier, which `canonical_move_verdict`
            // arbitrates on. `None` for a fallback answer (no election ran) and from
            // a pre-cure coordinator, which the guard reads as "carries no
            // election". This is what makes an elected head CONSUMABLE by an
            // already-declared row; without it the guard compared head-ACTION
            // timestamps and refused every move the DHT had already decided.
            head.canonical_ordering(),
        );
    }
    // A fallback answer carries no election; `canonical_ordering()` is `None`.
    crate::db::content_diesel::stamp_declared_head_mode(
        &mut conn,
        app_ctx,
        &c.id,
        head.head_action_hash.as_str(),
        Some(head.declared_at),
        Some(patch),
        crate::db::content_diesel::StampMode::GapFill,
        head.canonical_ordering(),
    )
}

// ============================================================================
// Collectives reconcile arm (cross-peer collective identity)
// ============================================================================

/// Discovery-side output for the collectives arm. Mirrors [`ContentDiscovery`];
/// the tracker is keyed by `collective_cid` (the reconciliation identity), NOT
/// by the diesel row id (a peer-local routing alias).
pub struct CollectivesDiscovery {
    tracker: GapTracker,
    /// cid → the FIRST peer-advertised routing alias for it. Passed to the heal
    /// as a merge CANDIDATE: honored only when a local row exists under that id
    /// AND carries no cid (see [`crate::db::collectives::CollectiveProjection`]).
    alias_by_cid: std::collections::HashMap<String, String>,
    /// cid → the first peer that advertised it (for the heal WARN).
    discovered_by: std::collections::HashMap<String, String>,
    /// Advertised cids whose local alias row already carries a DIFFERENT cid.
    /// Counted + WARN-logged, never enqueued (see the module doc).
    divergent_cid: usize,
    /// Gap cids the cross-sweep [`MissLedger`] held back this sweep. Published on
    /// `elohim_projection_reconcile_exhausted{stream="collectives"}`.
    exhausted_persistent: usize,
    peers_asked: usize,
    ids_discovered: usize,
    local_anchored: usize,
    /// This arm actually OBSERVED the state it reports — see
    /// [`ReaDiscovery::measured`].
    measured: bool,
}

impl CollectivesDiscovery {
    /// Empty discovery (db unavailable this tick) — the heal leg has nothing to
    /// do. `peers_asked` records how many peers answered before the db failure
    /// so the discovery log stays honest. UNMEASURED by construction.
    fn empty(peers_asked: usize) -> Self {
        Self {
            tracker: GapTracker::new(MAX_RETRIES),
            alias_by_cid: std::collections::HashMap::new(),
            discovered_by: std::collections::HashMap::new(),
            divergent_cid: 0,
            exhausted_persistent: 0,
            peers_asked,
            ids_discovered: 0,
            local_anchored: 0,
            measured: false,
        }
    }
}

/// How ONE advertised `(routing-alias id, collective_cid)` pair classifies
/// against the local `collectives` projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CollectiveGap {
    /// The cid is held under no local id, and no local row exists under the
    /// advertised alias either. Heal CREATES a cid-keyed row from the own
    /// conductor's `Collective` entry. Unlike the content arm — which refuses to
    /// fabricate because content BYTES are the acquisition plane's job — a
    /// `Collective` entry is carried whole by the DHT, so on a full-arc fleet the
    /// own conductor can answer for it without any peer's bytes.
    AbsentLocal,
    /// A local row exists under the advertised alias but carries NO cid — the
    /// pre-coherence seed row. Heal STAMPS the conductor-verified cid onto it
    /// (one household, one row).
    CidGap,
    /// A local row exists under the advertised alias and already carries a
    /// DIFFERENT cid. Heal refuses: `collectives` has no declaration-ordering
    /// column, so no forward move is provable. Counted + logged, not enqueued.
    Divergent,
    /// The cid is already anchored locally under some id, or the peer advertised
    /// no cid at all (a NULL-cid row should never be advertised — see ruling 1 —
    /// but an empty value is treated as no evidence, never as a gap).
    InSync,
    /// The cid IS held locally, but under a DIFFERENT routing alias than the peer
    /// advertises (peer: `family-dowell`, local: `collective:uhCkk…`).
    ///
    /// 2026-09-12 (doorway-footprint-convergence): this state was silently
    /// `InSync`, because the arm's convergence contract is "I hold this cid under
    /// SOME id, regardless of alias". That contract is correct for the arm — the
    /// cid IS the DHT identity — but it made a REAL divergence invisible to
    /// anything downstream that keys on the alias. The household-resilience fold
    /// did exactly that, and two doorways testified different footprints while
    /// every peer reported `divergent{collectives} 0` and `converged: true`.
    ///
    /// The fold has since moved onto the cid (`services::household_identity`), so
    /// this is no longer a correctness gap — but it stays NAMED and counted,
    /// because "converged" reporting that cannot see a live alias split is the
    /// thing that cost the diagnosis. Heal is deliberately NOT enqueued: the cid
    /// is present, there is nothing to fetch, and `collectives` carries no
    /// declaration ordering that could prove which alias should win.
    AliasDivergent,
}

/// Pure diff for ONE advertised `(id, peer_cid)` pair.
///
/// - `local_cids` — every `collective_cid` this peer holds, under any id (from
///   the NOT-NULL inventory). Membership here means "I already have this
///   collective", regardless of which routing alias it sits under.
/// - `present` — reach-agnostic local presence of the advertised diesel `id`.
/// - `local_cid_by_id` — `id → cid` for anchored rows only; an id present in
///   `present` but ABSENT here is an un-anchored (NULL-cid) row.
pub(crate) fn classify_collective_gap(
    id: &str,
    peer_cid: Option<&str>,
    local_cids: &std::collections::HashSet<String>,
    present: &std::collections::HashSet<String>,
    local_cid_by_id: &std::collections::HashMap<String, String>,
) -> CollectiveGap {
    // Ruling 1: a row with no DHT identity carries nothing to reconcile ON.
    // Responders never advertise one; an empty value here is defensive.
    let Some(cid) = peer_cid.map(str::trim).filter(|c| !c.is_empty()) else {
        return CollectiveGap::InSync;
    };
    if local_cids.contains(cid) {
        // The cid is held. Whether it sits under the SAME routing alias the peer
        // advertises is a separate question — and one this arm used to discard.
        return if local_cid_by_id.get(id).map(String::as_str) == Some(cid) {
            CollectiveGap::InSync
        } else {
            CollectiveGap::AliasDivergent
        };
    }
    if !present.contains(id) {
        return CollectiveGap::AbsentLocal;
    }
    match local_cid_by_id.get(id) {
        None => CollectiveGap::CidGap,
        Some(_) => CollectiveGap::Divergent,
    }
}

/// Discovery phase of the `collectives` reconcile. No conductor call happens
/// here — [`heal_collectives`] owns that.
///
/// 1. Build the local anchored inventory (`id → collective_cid`, NOT-NULL only).
/// 2. Ask every connected peer for its `ProjectionInventory { collectives }`.
/// 3. One `collective_ids_present` query resolves local presence for every
///    advertised routing alias.
/// 4. Classify each advertised pair via [`classify_collective_gap`]; absent +
///    cid-gap ids feed a per-sweep [`GapTracker`] keyed by cid.
///
/// A cid this node cannot even DECODE (`collective:{action_hash}` malformed, or
/// a foreign prefix) is dropped at discovery rather than enqueued: it can never
/// resolve, so enqueuing it would burn a conductor round-trip every sweep
/// forever.
async fn discover_collectives(
    p2p: &dyn ReconcilePeers,
    pool: &DbPool,
    window: &mut InventoryWindow,
    misses: &mut MissLedger,
) -> CollectivesDiscovery {
    let app_ctx = crate::db::AppContext::default_lamad();
    let sweep_offset = window.offset_for(PROJECTION_INVENTORY_TABLE_COLLECTIVES);
    let mut max_peer_total: u64 = 0;

    // (1) Local anchored inventory. Offset 0 / i64::MAX: the LOCAL diff needs the
    // WHOLE local set (the rotating window only bounds the PEER ask).
    let local_cid_by_id: std::collections::HashMap<String, String> = {
        let mut conn = match pool.get() {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[collectives]: db conn failed; skipping sweep");
                return CollectivesDiscovery::empty(0);
            }
        };
        match crate::db::collectives::list_collective_cid_inventory(
            &mut conn,
            &app_ctx,
            0,
            i64::MAX,
        ) {
            Ok((rows, _total)) => rows.into_iter().collect(),
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[collectives]: local inventory failed; skipping sweep");
                return CollectivesDiscovery::empty(0);
            }
        }
    };
    let local_anchored = local_cid_by_id.len();
    let local_cids: std::collections::HashSet<String> = local_cid_by_id.values().cloned().collect();

    // (2) Ask connected peers.
    let peers = p2p.list_peers().await;
    let mut peers_asked = 0usize;
    let mut ids_discovered = 0usize;
    // Advertised (id, cid) pairs, first-writer-wins per id.
    let mut advertised: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut advertised_by: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    for peer in &peers {
        let request = ViewFederationRequest {
            view_kind: ViewKind::ProjectionInventory {
                filter: None,
                table: PROJECTION_INVENTORY_TABLE_COLLECTIVES.to_string(),
            },
            agent_cid: p2p.agent_pubkey().to_string(),
            request_id: uuid::Uuid::new_v4().to_string(),
            inventory_offset: Some(sweep_offset),
            head_corpus_digest: None,
        };
        // Q11 atomic timing budget: the inventory-page RPC itself, per peer
        // per table — timed regardless of outcome (a timeout is a real cost).
        let inventory_page_started = std::time::Instant::now();
        let call_result = p2p
            .view_federate(&peer.peer_id, request, PEER_TIMEOUT)
            .await;
        crate::metrics::observe_atom_duration(
            crate::metrics::ConvergenceAtom::InventoryPage,
            inventory_page_started.elapsed(),
        );
        let resp = match call_result {
            Ok(r) => r,
            Err(_) => continue, // peer offline/timeout — discovery is best-effort
        };
        peers_asked += 1;

        let payload: ProjectionInventoryPayload = match serde_json::from_value(
            resp.slice.payload.0.clone(),
        ) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(
                    target: "elohim_storage::projection_reconcile",
                    peer = %peer.peer_id,
                    error = %e,
                    "projection-reconcile[collectives]: peer inventory payload undecodable; skipping peer"
                );
                continue;
            }
        };

        max_peer_total = max_peer_total.max(payload.total as u64);
        let windowed =
            (sweep_offset as usize).saturating_add(payload.entries.len()) < payload.total;

        tracing::info!(
            target: "elohim_storage::projection_reconcile",
            peer = %peer.peer_id,
            entries = payload.entries.len(),
            peer_total = payload.total,
            offset = sweep_offset,
            windowed = windowed,
            "projection-reconcile[collectives]: peer inventory received"
        );

        ids_discovered += payload.entries.len();
        for entry in &payload.entries {
            if entry.dht_anchor_hash.trim().is_empty() {
                continue; // ruling 1 — no DHT identity, nothing to reconcile on
            }
            advertised
                .entry(entry.id.clone())
                .or_insert_with(|| entry.dht_anchor_hash.clone());
            advertised_by
                .entry(entry.id.clone())
                .or_insert_with(|| peer.peer_id.clone());
        }
    }

    window.advance(
        PROJECTION_INVENTORY_TABLE_COLLECTIVES,
        sweep_offset,
        max_peer_total,
    );
    // Window-progress companions, measured-gated (see the REA arm's twin call).
    if peers_asked > 0 {
        crate::metrics::set_projection_reconcile_window_gauges(
            "collectives",
            u64::from(sweep_offset),
            max_peer_total.min(MAX_INVENTORY_WINDOW_TOTAL),
        );
    }

    // (3) One presence query for the advertised routing aliases.
    let advertised_ids: Vec<String> = advertised.keys().cloned().collect();
    let present: std::collections::HashSet<String> = {
        let mut conn = match pool.get() {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "projection-reconcile[collectives]: db conn failed for presence; skipping heal");
                return CollectivesDiscovery::empty(peers_asked);
            }
        };
        // Chunk under SQLITE_MAX_VARIABLE_NUMBER (see `collective_ids_present`).
        const PRESENCE_CHUNK: usize = 500;
        let mut acc = std::collections::HashSet::new();
        for chunk in advertised_ids.chunks(PRESENCE_CHUNK) {
            match crate::db::collectives::collective_ids_present(&mut conn, &app_ctx, chunk) {
                Ok(s) => acc.extend(s),
                Err(e) => {
                    tracing::warn!(error = %e, "projection-reconcile[collectives]: presence query failed; skipping heal");
                    return CollectivesDiscovery::empty(peers_asked);
                }
            }
        }
        acc
    };

    // (4) Classify → gap set, keyed by cid.
    let mut gap_cids: Vec<String> = Vec::new();
    let mut alias_by_cid: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut discovered_by: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut divergent_cid = 0usize;
    let mut alias_divergent = 0usize;
    let mut undecodable = 0usize;

    for (id, cid) in &advertised {
        match classify_collective_gap(
            id,
            Some(cid.as_str()),
            &local_cids,
            &present,
            &local_cid_by_id,
        ) {
            CollectiveGap::InSync => {}
            CollectiveGap::AliasDivergent => {
                // NOT folded into `divergent_cid`: that counter feeds
                // `divergent_actionable` and the `converged` predicate, and this
                // state is not actionable (the cid is present; nothing to fetch,
                // and no declaration ordering could prove which alias wins).
                // Counting it there would pin `converged: false` forever on any
                // fleet with a legitimate alias split. It is NAMED and logged so
                // the split is visible — which is exactly what was missing when
                // two doorways testified different footprints while every peer
                // reported `divergent{collectives} 0`.
                alias_divergent += 1;
                tracing::warn!(
                    target: "elohim_storage::projection_reconcile",
                    collective_id = %id,
                    peer_cid = %cid,
                    local_alias = %local_cid_by_id
                        .iter()
                        .find(|(_, c)| c.as_str() == cid.as_str())
                        .map(|(i, _)| i.as_str())
                        .unwrap_or(""),
                    "projection-reconcile[collectives]: ALIAS-DIVERGENT — the cid is \
                     held locally under a DIFFERENT routing alias than the peer \
                     advertises; the cid IS converged, but any consumer keying on \
                     the alias will disagree across peers"
                );
            }
            CollectiveGap::Divergent => {
                divergent_cid += 1;
                tracing::warn!(
                    target: "elohim_storage::projection_reconcile",
                    collective_id = %id,
                    peer_cid = %cid,
                    local_cid = %local_cid_by_id.get(id).map(String::as_str).unwrap_or(""),
                    "projection-reconcile[collectives]: DIVERGENT cid on the same routing alias — \
                     heal fills, never moves (no declaration ordering on `collectives` to prove a \
                     forward move); a canonical channel must resolve this"
                );
            }
            CollectiveGap::AbsentLocal | CollectiveGap::CidGap => {
                // A cid we cannot decode can never resolve — never enqueue it.
                if let Err(e) = crate::services::conductor_writes::decode_collective_cid(cid) {
                    undecodable += 1;
                    tracing::warn!(
                        target: "elohim_storage::projection_reconcile",
                        collective_id = %id,
                        peer_cid = %cid,
                        error = %e,
                        "projection-reconcile[collectives]: undecodable peer cid; not enqueued"
                    );
                    continue;
                }
                if alias_by_cid.contains_key(cid) {
                    continue; // already enqueued under another routing alias
                }
                alias_by_cid.insert(cid.clone(), id.clone());
                if let Some(peer) = advertised_by.get(id) {
                    discovered_by.insert(cid.clone(), peer.clone());
                }
                gap_cids.push(cid.clone());
            }
        }
    }

    if undecodable > 0 {
        tracing::warn!(
            target: "elohim_storage::projection_reconcile",
            undecodable,
            "projection-reconcile[collectives]: dropped undecodable peer cids this sweep"
        );
    }

    if alias_divergent > 0 {
        tracing::warn!(
            target: "elohim_storage::projection_reconcile",
            alias_divergent,
            "projection-reconcile[collectives]: cids held under a DIFFERENT local routing \
             alias than the advertising peer this sweep — converged on the cid, split on \
             the alias; downstream folds MUST key on the cid (services::household_identity)"
        );
    }

    // Cross-sweep retry budget (see [`MissLedger`]). The gap key IS the cid here,
    // so "new evidence" can only ever arrive as a NEW key — the ledger's
    // evidence field is the cid itself and the DORMANCY LAPSE is this arm's only
    // exit. The wall-clock ladder is therefore load-bearing here in a way it is
    // not on the anchor-carrying arms: a cid this conductor cannot resolve backs
    // off 1h → 2h → … → 24h and is re-asked daily thereafter, never written off.
    let mut exhausted_persistent = 0usize;
    let mut admitted: Vec<String> = Vec::with_capacity(gap_cids.len());
    for cid in gap_cids {
        // Divergent collectives cids are never enqueued (refused BY
        // CONSTRUCTION — see the module doc above); every gap admitted here is
        // a plain absence, never a divergence.
        match misses.admit(PROJECTION_INVENTORY_TABLE_COLLECTIVES, &cid, &cid, false) {
            Admission::Retry => admitted.push(cid),
            Admission::Exhausted => exhausted_persistent += 1,
        }
    }

    let mut tracker = GapTracker::new(MAX_RETRIES);
    tracker.discover(admitted);

    CollectivesDiscovery {
        tracker,
        alias_by_cid,
        discovered_by,
        divergent_cid,
        exhausted_persistent,
        peers_asked,
        ids_discovered,
        local_anchored,
        // See `ReaDiscovery`'s twin field for the why: OBSERVED, not merely
        // "no error thrown" — a peer-partition sweep must not read as measured.
        measured: peers_asked > 0,
    }
}

/// What one collectives heal leg produced.
struct CollectivesHealOutcome {
    /// Rows that actually converged (created, or an alias row filled).
    healed: usize,
    /// Gaps the own conductor could not resolve at all (`Ok(None)`).
    conductor_missing: usize,
}

/// Heal phase of the `collectives` reconcile: for each discovered cid, read the
/// OWN conductor's `imagodei::get_collective_by_action` and project through the
/// SHARED mapping in `GapFill` mode. `None` → `mark_failed`, retried next sweep.
///
/// Row content comes EXCLUSIVELY from the own conductor's `Collective` entry;
/// the only peer-derived value that reaches the projection is the routing-alias
/// merge CANDIDATE, and that is honored only when a local row already exists
/// under it AND carries no cid (fills, never moves).
async fn heal_collectives(
    tracker: &mut GapTracker,
    alias_by_cid: &std::collections::HashMap<String, String>,
    discovered_by: &std::collections::HashMap<String, String>,
    hc: &Arc<HcClient>,
    pool: &DbPool,
    pacing: &HealPacing,
    receipts: &ReadReceipts,
) -> CollectivesHealOutcome {
    use crate::db::collectives::CollectiveProjectionOutcome as Outcome;

    let app_ctx = crate::db::AppContext::default_lamad();
    let leg_start = std::time::Instant::now();
    let mut healed = 0usize;
    let mut conductor_missing = 0usize;

    let mut circuit = HealCircuit::new(pacing.circuit_timeout_threshold);
    for cid in tracker.pending_ids() {
        let attempt = call_with_retry(pacing, || {
            crate::services::conductor_writes::get_collective_by_cid(hc, &cid)
        })
        .await;
        receipt_read(
            receipts,
            PROJECTION_INVENTORY_TABLE_COLLECTIVES,
            &cid,
            &attempt.result,
        );
        circuit.record(&attempt.result);
        match attempt.result {
            Ok(Some(wire)) => {
                let merge_onto = alias_by_cid.get(&cid).map(String::as_str);
                match heal_collective_one(&cid, &wire, merge_onto, pool, &app_ctx) {
                    Ok(outcome @ (Outcome::Created | Outcome::AliasMerged)) => {
                        tracker.mark_completed(&cid);
                        healed += 1;
                        let peer = discovered_by
                            .get(&cid)
                            .cloned()
                            .unwrap_or_else(|| "unknown".to_string());
                        tracing::warn!(
                            target: "elohim_storage::projection_reconcile",
                            collective_cid = %cid,
                            discovered_via_peer = %peer,
                            retried = attempt.retried,
                            ?outcome,
                            "projection-reconcile[collectives]: HEALED collective from own conductor (peer discovery)"
                        );
                        crate::metrics::inc_projection_heal_outcome(
                            "collectives",
                            if attempt.retried {
                                HealOutcomeKind::TimeoutRetried.label()
                            } else {
                                HealOutcomeKind::Healed.label()
                            },
                        );
                    }
                    Ok(Outcome::Refreshed) => {
                        // The row already carried this cid — value fields were
                        // refreshed but nothing converged. Deliberately NOT
                        // counted as healed (the `Refreshed` discipline the
                        // content arm learned: a no-op counted as a cure hides
                        // a spinning heal plane).
                        tracker.mark_completed(&cid);
                        tracing::info!(
                            target: "elohim_storage::projection_reconcile",
                            collective_cid = %cid,
                            "projection-reconcile[collectives]: row already anchored to this cid — refreshed, nothing converged"
                        );
                        crate::metrics::inc_projection_heal_outcome(
                            "collectives",
                            HealOutcomeKind::Refreshed.label(),
                        );
                    }
                    Ok(Outcome::SkippedDeclared) => {
                        tracker.mark_completed(&cid);
                        tracing::info!(
                            target: "elohim_storage::projection_reconcile",
                            collective_cid = %cid,
                            "projection-reconcile[collectives]: alias row already carries a different cid — heal left it to the canonical channels"
                        );
                        crate::metrics::inc_projection_heal_outcome(
                            "collectives",
                            HealOutcomeKind::RefusedDeclared.label(),
                        );
                    }
                    Err(e) => {
                        tracing::warn!(collective_cid = %cid, error = %e, "projection-reconcile[collectives]: projection failed; retry next sweep");
                        tracker.mark_failed(&cid);
                        crate::metrics::inc_projection_heal_outcome(
                            "collectives",
                            HealOutcomeKind::Failed.label(),
                        );
                    }
                }
            }
            Ok(None) => {
                // Conductor can't see it yet (not gossiped in / foreign DHT) —
                // retried on the NEXT sweep via a fresh inventory diff.
                conductor_missing += 1;
                tracing::debug!(collective_cid = %cid, "projection-reconcile[collectives]: own conductor returned None; retry next sweep");
                tracker.mark_failed(&cid);
                crate::metrics::inc_projection_heal_outcome(
                    "collectives",
                    HealOutcomeKind::Missing.label(),
                );
            }
            Err(e) => {
                let transient = is_transient_conductor_error(&e);
                tracing::warn!(collective_cid = %cid, error = %e, transient, "projection-reconcile[collectives]: conductor resolve failed; retry next sweep");
                tracker.mark_failed(&cid);
                crate::metrics::inc_projection_heal_outcome(
                    "collectives",
                    if transient {
                        HealOutcomeKind::TimeoutExhausted.label()
                    } else {
                        HealOutcomeKind::Failed.label()
                    },
                );
            }
        }

        // Per-leg budget: yield so the leg recycles next sweep (see `heal_rea`).
        if leg_start.elapsed() >= pacing.collectives_leg_budget {
            tracing::info!(
                target: "elohim_storage::projection_reconcile",
                budget_secs = pacing.collectives_leg_budget.as_secs(),
                healed,
                "projection-reconcile[collectives]: heal hit leg budget — yielding, remaining gaps resume next sweep"
            );
            break;
        }

        // Unresponsive-conductor circuit: shed the rest of the leg rather than
        // stack more abandoned-but-still-executing calls on it (see `HealCircuit`).
        if circuit.is_open() {
            tracing::warn!(
                target: "elohim_storage::projection_reconcile",
                consecutive_timeouts = circuit.consecutive_timeouts(),
                healed,
                "projection-reconcile[collectives]: OPENED the unresponsive-conductor circuit — shedding the rest of the leg, remaining gaps resume next sweep"
            );
            break;
        }
    }

    // END-OF-ARM caught_up — see the same call at the end of `heal_content` for
    // why an arm that skips this publishes a structurally-false bit.
    tracker.update_caught_up();
    CollectivesHealOutcome {
        healed,
        conductor_missing,
    }
}

/// Project ONE conductor-read `Collective` into local SQL via the SHARED
/// mapping in `GapFill` mode (heal fills, never moves).
fn heal_collective_one(
    collective_cid: &str,
    wire: &crate::services::conductor_writes::CollectiveWire,
    merge_onto_id: Option<&str>,
    pool: &DbPool,
    app_ctx: &crate::db::AppContext,
) -> Result<crate::db::collectives::CollectiveProjectionOutcome, crate::error::StorageError> {
    let mut conn = pool
        .get()
        .map_err(|e| crate::error::StorageError::Internal(format!("pool: {e}")))?;
    crate::db::collectives::project_collective(
        &mut conn,
        app_ctx,
        &crate::db::collectives::CollectiveProjection {
            collective_cid,
            display_name: &wire.display_name,
            founder_agent_cid: Some(&wire.founder_agent_cid),
            charter: Some(&wire.charter),
            merge_onto_id,
            mode: crate::db::collectives::CollectiveStampMode::GapFill,
        },
    )
}

#[cfg(test)]
mod rea_row_gap_tests {
    use super::*;

    const ANCHOR_A: &str = "uhCkkAlphaCommitmentActionHash0000000000000";
    const ANCHOR_B: &str = "uhCkkBravoCommitmentActionHash0000000000000";

    #[test]
    fn absent_locally_is_a_gap_regardless_of_what_the_peer_carries() {
        assert_eq!(
            classify_rea_row_gap(None, ANCHOR_A, Some("active")),
            ReaRowGap::AbsentLocal
        );
        assert_eq!(classify_rea_row_gap(None, "", None), ReaRowGap::AbsentLocal);
    }

    #[test]
    fn agreeing_on_both_axes_is_in_sync() {
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "active")), ANCHOR_A, Some("active")),
            ReaRowGap::InSync
        );
    }

    /// THE 2026-09-12c class: same anchor, different standing. This read as
    /// `InSync` before the state axis existed, which is why custody rows
    /// travelled and custody STANDING did not.
    #[test]
    fn same_anchor_different_state_is_state_divergent() {
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "proposed")), ANCHOR_A, Some("active")),
            ReaRowGap::StateDivergent
        );
    }

    /// A peer that carries no anchor at all still proves a standing divergence:
    /// an un-anchored peer is not evidence about the ANCHOR, but its state is
    /// evidence about the state.
    #[test]
    fn an_unanchored_peer_can_still_prove_state_divergence() {
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "proposed")), "", Some("active")),
            ReaRowGap::StateDivergent
        );
    }

    #[test]
    fn anchor_divergence_wins_over_state_divergence_so_one_row_counts_once() {
        // Both axes disagree. Reporting both would double-count ONE divergence,
        // and the anchor is the stronger evidence (the entry itself moved).
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "proposed")), ANCHOR_B, Some("active")),
            ReaRowGap::AnchorDivergent
        );
    }

    /// THE 2026-09-13 class: the LOCAL row is the more advanced one. matthew
    /// held `active` while a peer still advertised `proposed`, and the
    /// direction-blind classifier made MATTHEW carry the gap — re-reading its own
    /// conductor, getting back the state it already had, and cycling the id
    /// through the `MissLedger` forever. The lagging peer carries this one.
    #[test]
    fn a_local_row_ahead_of_the_peer_is_in_sync_for_that_peer() {
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "active")), ANCHOR_A, Some("proposed")),
            ReaRowGap::InSync
        );
        // The live sample, verbatim: custody-blob-1f47dbf7c8d2c439 on matthew.
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "active")), "", Some("proposed")),
            ReaRowGap::InSync
        );
        // Same rank, different spelling — the DNA mints `created` where the REA
        // default fills `proposed`. Neither teaches the other anything.
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "created")), ANCHOR_A, Some("proposed")),
            ReaRowGap::InSync
        );
    }

    /// A withdrawn commitment is SETTLED: it outranks every live state, so a peer
    /// still watching it run is behind, not ahead. All three withdrawn states
    /// behave identically (`commitment_withdrawn_states::ALL`).
    #[test]
    fn a_withdrawn_local_row_learns_nothing_from_a_peer_still_calling_it_live() {
        for withdrawn in crate::db::models::commitment_withdrawn_states::ALL {
            for peer_state in ["proposed", "created", "accepted", "activated", "active"] {
                assert_eq!(
                    classify_rea_row_gap(Some((ANCHOR_A, withdrawn)), ANCHOR_A, Some(peer_state)),
                    ReaRowGap::InSync,
                    "local {withdrawn} vs peer {peer_state}"
                );
            }
        }
    }

    /// Every step of the inherited ladder, in both directions, so the order is
    /// pinned rather than implied by two spot checks.
    #[test]
    fn the_lifecycle_ladder_is_ordered_in_both_directions() {
        let ladder = ["proposed", "accepted", "active", "fulfilled"];
        for (i, behind) in ladder.iter().enumerate() {
            for ahead in &ladder[i + 1..] {
                assert_eq!(
                    classify_rea_row_gap(Some((ANCHOR_A, behind)), ANCHOR_A, Some(ahead)),
                    ReaRowGap::StateDivergent,
                    "local {behind} is behind peer {ahead} — actionable"
                );
                assert_eq!(
                    classify_rea_row_gap(Some((ANCHOR_A, ahead)), ANCHOR_A, Some(behind)),
                    ReaRowGap::InSync,
                    "local {ahead} is ahead of peer {behind} — not this peer's gap"
                );
            }
        }
    }

    /// An UNKNOWN state string keeps the pre-2026-09-13 behaviour (divergent) on
    /// EITHER side: a vocabulary this order has not grown yet is never evidence
    /// of being ahead. It is named apart in the log so a rising share is visible.
    #[test]
    fn an_unordered_state_keeps_the_conservative_behaviour_under_its_own_reason() {
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "active")), ANCHOR_A, Some("quiesced")),
            ReaRowGap::StateDivergent
        );
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "quiesced")), ANCHOR_A, Some("active")),
            ReaRowGap::StateDivergent
        );
        assert_eq!(
            state_divergent_reason("active", "quiesced"),
            "unordered-state"
        );
        assert_eq!(
            state_divergent_reason("quiesced", "active"),
            "unordered-state"
        );
        assert_eq!(state_divergent_reason("proposed", "active"), "peer-ahead");
    }

    /// Empty peer values are NO EVIDENCE, never divergence — a pre-cure peer
    /// (which omits `commitmentState` entirely) and an un-anchored peer must not
    /// manufacture gaps for a row that is fine.
    #[test]
    fn empty_peer_values_are_no_evidence() {
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "active")), "", None),
            ReaRowGap::InSync
        );
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "active")), ANCHOR_A, Some("")),
            ReaRowGap::InSync
        );
        assert_eq!(
            classify_rea_row_gap(Some((ANCHOR_A, "active")), ANCHOR_A, Some("  ")),
            ReaRowGap::InSync
        );
    }
}

#[cfg(test)]
mod collectives_gap_tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    const CID_A: &str = "collective:uhCkkAlphaCollectiveActionHash00000000000";
    const CID_B: &str = "collective:uhCkkBravoCollectiveActionHash00000000000";

    /// (local_cids, present, local_cid_by_id) from an anchored inventory plus
    /// extra un-anchored ids that exist locally.
    fn fixture(
        anchored: &[(&str, &str)],
        unanchored_ids: &[&str],
    ) -> (HashSet<String>, HashSet<String>, HashMap<String, String>) {
        let local_cid_by_id: HashMap<String, String> = anchored
            .iter()
            .map(|(id, cid)| (id.to_string(), cid.to_string()))
            .collect();
        let local_cids: HashSet<String> = local_cid_by_id.values().cloned().collect();
        let mut present: HashSet<String> = local_cid_by_id.keys().cloned().collect();
        present.extend(unanchored_ids.iter().map(|s| s.to_string()));
        (local_cids, present, local_cid_by_id)
    }

    #[test]
    fn absent_local_when_neither_cid_nor_alias_is_held() {
        let (cids, present, by_id) = fixture(&[], &[]);
        assert_eq!(
            classify_collective_gap("household-dowell", Some(CID_A), &cids, &present, &by_id),
            CollectiveGap::AbsentLocal,
            "a collective this peer has never seen is healable — the own conductor \
             carries the entry on a full-arc fleet"
        );
    }

    #[test]
    fn cid_gap_when_alias_row_is_present_but_unanchored() {
        // The scenario-2 shape: a pre-coherence seed row under the slug, whose
        // real cid only exists on the AUTHORING conductor.
        let (cids, present, by_id) = fixture(&[], &["household-dowell"]);
        assert_eq!(
            classify_collective_gap("household-dowell", Some(CID_A), &cids, &present, &by_id),
            CollectiveGap::CidGap
        );
    }

    #[test]
    fn divergent_when_alias_row_carries_a_different_cid() {
        let (cids, present, by_id) = fixture(&[("household-dowell", CID_A)], &[]);
        assert_eq!(
            classify_collective_gap("household-dowell", Some(CID_B), &cids, &present, &by_id),
            CollectiveGap::Divergent,
            "heal must not move an anchored row: `collectives` has no declaration \
             ordering to prove a forward move"
        );
    }

    #[test]
    fn in_sync_when_the_cid_is_already_held_under_the_same_alias() {
        let (cids, present, by_id) = fixture(&[("household-dowell", CID_A)], &[]);
        assert_eq!(
            classify_collective_gap("household-dowell", Some(CID_A), &cids, &present, &by_id),
            CollectiveGap::InSync
        );
    }

    /// The identity is the CID, not the routing alias: holding the cid under a
    /// DIFFERENT local id is NOT a heal gap — healing would duplicate the row.
    ///
    /// But it is not silence either. Until 2026-09-12 this returned `InSync`, and
    /// the arm's "converged" reporting therefore could not see a live alias split:
    /// every peer reported `divergent{collectives} 0` and `converged: true` while
    /// the household-resilience fold — which keyed on the alias — had two doorways
    /// testifying different footprints. The state is now NAMED
    /// ([`CollectiveGap::AliasDivergent`]), counted, and logged; it is still never
    /// enqueued for heal.
    #[test]
    fn alias_divergent_when_the_cid_is_held_under_a_different_alias() {
        let (cids, present, by_id) = fixture(&[(CID_A, CID_A)], &[]);
        assert_eq!(
            classify_collective_gap("household-dowell", Some(CID_A), &cids, &present, &by_id),
            CollectiveGap::AliasDivergent,
            "a cid-keyed local row satisfies the cid but NOT the advertised alias — \
             observable, never silent"
        );
    }

    /// The alias split is symmetric: a slug-keyed local row against a cid-keyed
    /// peer advertisement reads the same way.
    #[test]
    fn alias_divergent_is_symmetric() {
        let (cids, present, by_id) = fixture(&[("household-dowell", CID_A)], &[]);
        assert_eq!(
            classify_collective_gap(CID_A, Some(CID_A), &cids, &present, &by_id),
            CollectiveGap::AliasDivergent
        );
    }

    /// Alias agreement stays plain `InSync` — the new state must not fire on the
    /// healthy shape.
    #[test]
    fn same_alias_same_cid_is_not_alias_divergent() {
        let (cids, present, by_id) = fixture(&[("household-dowell", CID_A), (CID_A, CID_A)], &[]);
        assert_eq!(
            classify_collective_gap("household-dowell", Some(CID_A), &cids, &present, &by_id),
            CollectiveGap::InSync,
            "the advertised alias IS anchored to this cid locally"
        );
    }

    /// Ruling 1: a NULL / empty `collective_cid` carries no DHT identity, so it
    /// is never a gap — not even when the alias is locally absent. Responders
    /// never advertise such a row; this pins the consumer-side guard too.
    #[test]
    fn null_or_empty_peer_cid_is_never_a_gap() {
        let (cids, present, by_id) = fixture(&[], &[]);
        for peer_cid in [None, Some(""), Some("   ")] {
            assert_eq!(
                classify_collective_gap("household-dowell", peer_cid, &cids, &present, &by_id),
                CollectiveGap::InSync,
                "un-anchored advertisement {peer_cid:?} must not become a gap"
            );
        }
    }

    /// A pre-coherence row is upgradable IN PLACE: the same alias that reads
    /// InSync while un-advertised becomes a CidGap the moment a peer advertises
    /// a real cid for it, and InSync again once stamped.
    #[test]
    fn unanchored_row_upgrades_in_place_then_settles() {
        let (cids, present, by_id) = fixture(&[], &["household-dowell"]);
        assert_eq!(
            classify_collective_gap("household-dowell", Some(CID_A), &cids, &present, &by_id),
            CollectiveGap::CidGap
        );
        // …after the heal stamps it, the same advertisement is in-sync.
        let (cids, present, by_id) = fixture(&[("household-dowell", CID_A)], &[]);
        assert_eq!(
            classify_collective_gap("household-dowell", Some(CID_A), &cids, &present, &by_id),
            CollectiveGap::InSync
        );
    }

    /// The collectives leg budget is reserved and SMALLEST — it runs last and
    /// must never be able to starve the two arms ahead of it.
    #[test]
    fn collectives_leg_budget_is_the_smallest_reserved_slice() {
        let p = HealPacing::default();
        assert!(
            p.collectives_leg_budget <= p.rea_leg_budget
                && p.collectives_leg_budget <= p.content_leg_budget,
            "collectives runs last with the smallest reserved budget"
        );
    }
}

// ---------------------------------------------------------------------------
// Shard-location catch-up arm (Category C — custody convergence, cold path)
// ---------------------------------------------------------------------------

/// Catch-up reconcile for the `shard_locations` custody projection: fetch each
/// connected peer's custody inventory over `/elohim/view-federation/1.0.0` and
/// project every advertised claim as a `peer-announced` row via the SAME
/// never-overwrite-local rule the gossip hot path uses.
///
/// ## Why this differs from the REA / content arms
///
/// Custody is Category C: there is NO DHT notary for who-holds-what. The
/// announcing peer's own projection IS the heal source, so — unlike
/// [`discover_rea`] / [`discover_content`], which advertise only `(id, anchor)`
/// and heal row content from the OWN conductor — a custody inventory entry
/// carries the FULL [`CustodyAnnouncement`] and is applied directly. No conductor
/// is involved.
///
/// ## DORMANT until the responder serves the table
///
/// This is deliberately NOT wired into [`run_discovery`]/[`run_heal`] yet. The
/// view-federation responder (`p2p::view_federation::build_inventory_payload`)
/// returns an honest empty inventory for any table it does not know, and
/// `shard_locations` is not yet a known table there. Wiring this into the sweep
/// before the responder serves it would ship a guaranteed no-op that burns a
/// federation round-trip per peer every tick. Activate it once the responder
/// serves `table = "shard_locations"` with a `CustodyInventoryPayload` (see the
/// slice report for the exact responder + `run_discovery` insertions). Kept
/// `pub` so it compiles clean (no dead-code) as landed-but-dormant.
pub async fn reconcile_shard_locations_from_peers(p2p: &dyn ReconcilePeers, pool: &DbPool) {
    use crate::p2p::custody_announce::{
        CustodyInventoryPayload, PROJECTION_INVENTORY_TABLE_SHARD_LOCATIONS,
    };

    // Resolve THIS node's own agent_cid once for the self-drop guard.
    let self_agent_cid = pool
        .get()
        .ok()
        .and_then(|mut conn| crate::reconcile::custody::resolve_self_agent_cid(&mut conn, None));

    let peers = p2p.list_peers().await;
    let mut applied = 0usize;
    let mut dropped_weaker = 0usize;
    let mut dropped_self = 0usize;
    let mut peers_asked = 0usize;

    for peer in &peers {
        let request = ViewFederationRequest {
            view_kind: ViewKind::ProjectionInventory {
                filter: None,
                table: PROJECTION_INVENTORY_TABLE_SHARD_LOCATIONS.to_string(),
            },
            agent_cid: p2p.agent_pubkey().to_string(),
            request_id: uuid::Uuid::new_v4().to_string(),
            inventory_offset: None,
            head_corpus_digest: None,
        };
        // Q11 atomic timing budget: same inventory-page atom as the wired
        // discovery legs above (this one is dormant — see the doc comment on
        // `reconcile_shard_locations_from_peers` — but the RPC shape and cost
        // are identical, so it feeds the same series).
        let inventory_page_started = std::time::Instant::now();
        let call_result = p2p
            .view_federate(&peer.peer_id, request, PEER_TIMEOUT)
            .await;
        crate::metrics::observe_atom_duration(
            crate::metrics::ConvergenceAtom::InventoryPage,
            inventory_page_started.elapsed(),
        );
        let resp = match call_result {
            Ok(r) => r,
            Err(_) => continue, // peer offline/timeout — catch-up is best-effort
        };
        peers_asked += 1;

        let payload: CustodyInventoryPayload =
            match serde_json::from_value(resp.slice.payload.0.clone()) {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!(
                        target: "elohim_storage::custody",
                        peer = %peer.peer_id,
                        error = %e,
                        "custody catch-up: peer inventory payload undecodable; skipping peer"
                    );
                    continue;
                }
            };

        let Ok(mut conn) = pool.get() else { continue };
        let stats = crate::db::shard_locations::apply_custody_inventory(
            &mut conn,
            &payload.entries,
            self_agent_cid.as_deref(),
        );
        applied += stats.applied();
        dropped_weaker += stats.dropped_weaker;
        dropped_self += stats.dropped_self;
    }

    for _ in 0..applied {
        crate::metrics::inc_custody_announce("applied");
    }
    for _ in 0..dropped_weaker {
        crate::metrics::inc_custody_announce("dropped_weaker");
    }
    for _ in 0..dropped_self {
        crate::metrics::inc_custody_announce("dropped_self");
    }

    tracing::info!(
        target: "elohim_storage::custody",
        peers_asked,
        applied,
        dropped_weaker,
        dropped_self,
        "custody catch-up: shard-location reconcile complete"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::p2p::reconcile_rails::GapCounts;

    #[tokio::test]
    async fn state_publishes_and_accumulates_across_sweeps() {
        let state = ProjectionReconcileState::new();
        // Initial: nothing.
        let s0 = state.status().await;
        assert_eq!((s0.healed_total, s0.sweeps), (0, 0));

        // Sweep 1: healed 2, failed 1.
        state
            .publish_sweep(
                GapCounts {
                    pending: 0,
                    completed: 2,
                    failed: 1,
                    caught_up: true,
                    // The failed gap spent its budget: the sweep ended
                    // (caught_up) without healing it, so it did NOT converge.
                    exhausted: 1,
                    converged: false,
                },
                3,
                1,
                0,
                true,
            )
            .await;
        let s1 = state.status().await;
        assert_eq!(s1.completed, 2);
        assert_eq!(s1.failed, 1);
        assert_eq!(s1.peers_asked, 3);
        assert_eq!(s1.divergent_anchor, 1);
        assert_eq!(s1.healed_total, 2);
        assert_eq!(s1.sweeps, 1);
        assert!(s1.caught_up);

        // Sweep 2: healed 1 more — cumulative healed_total advances.
        state
            .publish_sweep(
                GapCounts {
                    pending: 0,
                    completed: 1,
                    failed: 0,
                    caught_up: true,
                    exhausted: 0,
                    converged: true,
                },
                2,
                0,
                0,
                true,
            )
            .await;
        let s2 = state.status().await;
        assert_eq!(s2.healed_total, 3);
        assert_eq!(s2.sweeps, 2);
        assert_eq!(s2.completed, 1);
        assert_eq!(s2.divergent_anchor, 0);
    }

    #[tokio::test]
    async fn a_sweep_with_divergent_anchors_is_not_converged() {
        // The live beta shape: every gap healed and the retry budget untouched,
        // but rows sit locally under an anchor no peer advertises. `caught_up`
        // says the sweep ended; it does NOT say this peer holds what its peers
        // hold. divergent_anchor alone must defeat convergence.
        let state = ProjectionReconcileState::new();
        state
            .publish_sweep(
                GapCounts {
                    pending: 0,
                    completed: 4,
                    failed: 0,
                    caught_up: true,
                    exhausted: 0,
                    converged: true, // the GAP LEDGER converged...
                },
                3,
                1860, // ...but 1860 rows diverge, so the PEER did not.
                0,    // ...and NONE of them is adjudicated.,
                true,
            )
            .await;

        let s = state.status().await;
        assert!(s.caught_up, "the sweep did finish");
        assert_eq!(s.divergent_anchor, 1860);
        assert_eq!(s.exhausted, 0);
        assert!(
            !s.converged,
            "divergent anchors mean this peer does NOT hold what its peers hold"
        );
    }

    #[tokio::test]
    async fn divergence_heal_is_forbidden_to_move_does_not_defeat_convergence() {
        // The live 12h shape on matthew: 6071 `refused_declared` heal outcomes
        // against 8 `healed`. Every one of those refusals is CORRECT — the local
        // row already carries a different declared head, and heal fills-never-
        // moves, so only a canonical channel may move it. Gating `converged` on
        // the divergence TOTAL therefore pinned the gauge at 0 fleet-wide for
        // 12h+: not a conservative reading, an unreadable one.
        //
        // Sibling of `retry_exhausted_gaps_are_caught_up_but_not_converged` in
        // reconcile_rails.rs — same lesson from the divergence side: a number
        // that cannot move is not a safety property.
        let state = ProjectionReconcileState::new();
        state
            .publish_sweep(
                GapCounts {
                    pending: 0,
                    completed: 8,
                    failed: 0,
                    caught_up: true,
                    exhausted: 0,
                    converged: true,
                },
                3,
                6071, // total divergence...
                6071, // ...ALL of it adjudicated (heal forbidden to move it).,
                true,
            )
            .await;

        let s = state.status().await;
        assert_eq!(
            s.divergent_anchor, 6071,
            "the TOTAL stays on the wire — adjudicated divergence must not vanish"
        );
        assert!(
            s.converged,
            "divergence heal is forbidden to move must not defeat convergence"
        );
    }

    #[tokio::test]
    async fn one_unadjudicated_divergent_row_still_defeats_convergence() {
        // The guard against the split becoming a whitewash: the honest half of
        // the old rule is kept. A single row NOBODY has adjudicated — no local
        // declaration, retry budget unspent — is divergence this sweep did not
        // resolve, and it defeats convergence exactly as before.
        let state = ProjectionReconcileState::new();
        state
            .publish_sweep(
                GapCounts {
                    pending: 0,
                    completed: 8,
                    failed: 0,
                    caught_up: true,
                    exhausted: 0,
                    converged: true,
                },
                3,
                6071,
                6070, // one row short of fully adjudicated,
                true,
            )
            .await;

        let s = state.status().await;
        assert_eq!(s.divergent_anchor, 6071);
        assert!(
            !s.converged,
            "unadjudicated divergence must still defeat convergence"
        );
    }

    #[test]
    fn conductor_behind_is_counted_apart_from_a_heal() {
        // The refusal must never be folded into `healed` — that fold is exactly
        // what let a resurrected contract read as convergence.
        assert_eq!(
            HealOutcomeKind::ConductorBehind.label(),
            "conductor_behind",
            "the refusal carries its own metric label"
        );
        assert_ne!(
            HealOutcomeKind::ConductorBehind.label(),
            HealOutcomeKind::Healed.label()
        );
    }

    /// Drive a reconcile arm's tracker through the REAL sweep shape: a fresh
    /// per-sweep tracker, one conductor answer per admitted gap, then the
    /// end-of-arm `update_caught_up`. `heal_ok` decides whether each gap healed
    /// or came back `Ok(None)`.
    ///
    /// This is what the arms actually do (`heal_rea` / `heal_content` /
    /// `heal_collectives` each mark every pending id exactly once), minus the
    /// conductor. Hand-built `GapCounts` cannot catch a predicate that is wrong
    /// about the shape the arms produce — the guard that read
    /// `retry_exhausted_gaps_are_caught_up_but_not_converged` was asserting a
    /// state (`exhausted > 0`) no reconcile arm can ever be in.
    fn sweep_arm(admitted: &[&str], heal_ok: bool) -> GapCounts {
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(admitted.iter().map(|s| s.to_string()).collect());
        for id in admitted {
            if heal_ok {
                tracker.mark_completed(id);
            } else {
                tracker.mark_failed(id);
            }
        }
        tracker.update_caught_up();
        tracker.counts()
    }

    #[tokio::test]
    async fn a_sweep_whose_every_gap_answered_none_does_not_claim_convergence() {
        // THE REAL PATH, and the reason the honesty floor exists. Every gap the
        // sweep attempted came back `Ok(None)` from the own conductor, so every
        // one was `mark_failed` — which DRAINS `pending` without re-queueing.
        // The arm therefore reports caught_up=true, pending=0 and (because the
        // per-sweep tracker cannot reach MAX_RETRIES) exhausted=0: byte-for-byte
        // the shape of a perfectly healed sweep. `failed` is the only surviving
        // evidence that nothing was resolved.
        let counts = sweep_arm(&["a", "b", "c"], false);
        assert_eq!(counts.completed, 0, "nothing healed");
        assert!(counts.caught_up, "mark_failed drained pending — sweep over");
        assert_eq!(
            counts.exhausted, 0,
            "the per-sweep tracker cannot exhaust — this is why `exhausted` \
             could never have been the term that pinned the gauge"
        );

        let state = ProjectionReconcileState::new();
        state.publish_sweep(counts, 6, 0, 0, true).await;
        let s = state.status().await;
        assert_eq!(s.failed, 3);
        assert!(
            !s.converged,
            "a sweep that resolved NONE of what it attempted must not converge"
        );
    }

    #[tokio::test]
    async fn a_sweep_that_healed_everything_it_attempted_converges() {
        // The other direction — the floor must not make convergence unreachable.
        let counts = sweep_arm(&["a", "b", "c"], true);
        let state = ProjectionReconcileState::new();
        state.publish_sweep(counts, 6, 0, 0, true).await;
        let s = state.status().await;
        assert_eq!((s.completed, s.failed), (3, 0));
        assert!(s.converged, "everything attempted was healed");
    }

    #[tokio::test]
    async fn an_unmeasured_sweep_never_claims_convergence() {
        // The N2 false-green on the wire field: `ReaDiscovery::empty()` and
        // friends return all-zero counts on a DB/query error, and `run_heal`
        // publishes them anyway. Those counts are INDISTINGUISHABLE from a
        // healthy in-sync sweep, so before the `measured` term a database
        // outage was the cheapest way to make this peer claim convergence.
        let nothing_observed = sweep_arm(&[], true);
        let state = ProjectionReconcileState::new();
        state.publish_sweep(nothing_observed, 0, 0, 0, false).await;
        assert!(
            !state.status().await.converged,
            "a sweep that observed nothing must not publish convergence"
        );

        // Same counts, honestly measured (an in-sync peer with no gaps): converged.
        let state = ProjectionReconcileState::new();
        state.publish_sweep(nothing_observed, 6, 0, 0, true).await;
        assert!(
            state.status().await.converged,
            "an in-sync measured sweep still converges — the floor is not a veto"
        );
    }

    #[tokio::test]
    async fn steady_state_with_ledger_exhausted_ids_converges() {
        // REACHABILITY: the floor must not become the next structurally-pinned
        // gauge. The live steady state is ~398 ledger-exhausted content ids and
        // ~1951 divergent rows. Neither reaches the tracker — the ledger holds
        // exhausted ids OUT of `admitted` (so they produce no `failed`), and the
        // divergent share is folded into `divergent_refused` and subtracted. A
        // sweep that heals the gaps it WAS admitted converges despite both.
        let counts = sweep_arm(&["admitted-1", "admitted-2"], true);
        let state = ProjectionReconcileState::new();
        state.publish_sweep(counts, 6, 1951, 1951, true).await;
        let s = state.status().await;
        assert_eq!(
            s.divergent_anchor, 1951,
            "the TOTAL stays on the wire — adjudicated backlog must never vanish"
        );
        assert!(
            s.converged,
            "an adjudicated backlog must not veto a sweep that did all it was given"
        );
    }

    #[tokio::test]
    async fn rea_divergence_the_own_conductor_confirms_does_not_defeat_convergence() {
        // The REA sibling of
        // `divergence_heal_is_forbidden_to_move_does_not_defeat_convergence`.
        // Live residue on the household pods: rea_divergent_anchor=12, static
        // across many sweeps (7 admitted + 5 ledger-exhausted), with
        // `divergent_refused{stream="rea"}` hardcoded 0 — so `converged` could
        // never move no matter how well the heal leg worked. Once the arm
        // adjudicates BOTH its classes, the same sweep converges.
        let state = ProjectionReconcileState::new();
        state
            .publish_sweep(
                GapCounts {
                    pending: 0,
                    completed: 7,
                    failed: 0,
                    caught_up: true,
                    exhausted: 5,
                    converged: true,
                },
                6,
                12, // total REA divergence...
                12, // ...5 retry-exhausted + 7 conductor-confirmed = all of it.,
                true,
            )
            .await;

        let s = state.status().await;
        assert_eq!(
            s.divergent_anchor, 12,
            "the TOTAL stays on the wire — adjudicated divergence must not vanish"
        );
        assert!(
            s.converged,
            "divergence the own conductor has confirmed is not divergence heal can resolve"
        );
    }

    #[tokio::test]
    async fn an_unadjudicated_rea_divergent_row_still_defeats_convergence() {
        // The guard against the REA split becoming a whitewash: a divergent row
        // whose conductor answer ADVANCED nothing and which the ledger has not
        // exhausted is divergence this sweep genuinely did not resolve.
        let state = ProjectionReconcileState::new();
        state
            .publish_sweep(
                GapCounts {
                    pending: 0,
                    completed: 7,
                    failed: 0,
                    caught_up: true,
                    exhausted: 5,
                    converged: true,
                },
                6,
                12,
                11, // one row short of fully adjudicated,
                true,
            )
            .await;

        let s = state.status().await;
        assert_eq!(s.divergent_anchor, 12);
        assert!(
            !s.converged,
            "unadjudicated REA divergence must still defeat convergence"
        );
    }

    #[test]
    fn miss_ledger_makes_max_retries_real_across_sweeps() {
        // The treadmill: the per-sweep GapTracker is rebuilt every tick, so its
        // own retry budget can never fire across sweeps — matthew re-asked its
        // conductor about the same ~1000 rows forever (~151k missing outcomes
        // in 12h) while `elohim_projection_reconcile_exhausted` published 0.
        let mut ledger = MissLedger::new();
        for sweep in 1..=MAX_RETRIES {
            assert_eq!(
                ledger.admit("content", "row-1", "anchor-A", false),
                Admission::Retry,
                "sweep {sweep} is still within budget"
            );
        }
        assert_eq!(
            ledger.admit("content", "row-1", "anchor-A", false),
            Admission::Exhausted,
            "budget spent against UNCHANGED evidence — stop asking"
        );
    }

    #[test]
    fn budget_spent_marks_the_last_granted_attempt_not_an_earlier_one() {
        // The heal leg's adjudication seam: `Ok(None)` on a divergent id is only
        // refused once the ledger has granted every attempt it is going to. Any
        // earlier, and a row the conductor simply had not caught up on yet would
        // be written off.
        let mut ledger = MissLedger::new();
        for sweep in 1..MAX_RETRIES {
            assert_eq!(
                ledger.admit("rea", "row-1", "anchor-A|active", true),
                Admission::Retry
            );
            assert!(
                !ledger.budget_spent("rea", "row-1"),
                "sweep {sweep} still has attempts left"
            );
        }
        assert_eq!(
            ledger.admit("rea", "row-1", "anchor-A|active", true),
            Admission::Retry,
            "the LAST granted attempt is still an attempt"
        );
        assert!(
            ledger.budget_spent("rea", "row-1"),
            "no further attempt will be granted under this evidence"
        );
        // Fresh evidence resets the budget — a graduation this peer has not seen
        // yet is not the claim we gave up on.
        assert_eq!(
            ledger.admit("rea", "row-1", "anchor-A|fulfilled", true),
            Admission::Retry
        );
        assert!(!ledger.budget_spent("rea", "row-1"));
        // An id the ledger never recorded has spent nothing.
        assert!(!ledger.budget_spent("rea", "never-seen"));
    }

    #[test]
    fn new_peer_evidence_re_admits_an_exhausted_id_immediately() {
        // Exhaustion is about a CLAIM, not an id: a peer advertising a different
        // anchor is not the thing we gave up on.
        let mut ledger = MissLedger::new();
        for _ in 0..=MAX_RETRIES {
            ledger.admit("content", "row-1", "anchor-A", false);
        }
        assert_eq!(
            ledger.admit("content", "row-1", "anchor-A", false),
            Admission::Exhausted
        );
        assert_eq!(
            ledger.admit("content", "row-1", "anchor-B", false),
            Admission::Retry,
            "a DIFFERENT advertised anchor is fresh evidence"
        );
    }

    // ── The miss-ledger dormancy ladder (2026-09-20 defect) ─────────────────
    //
    // Dormancy is WALL-CLOCK and LENGTHENS. Every test below injects the clock
    // through `admit_at` / `take_sweep_facts_at` — none sleeps, and none touches
    // the process-wide runtime-config registry (`with_schedule` is the seam, for
    // the parallel-test flake reason `heal_backoff::should_replay` documents).

    const DORMANCY_STREAM: &str = "content";
    const DORMANCY_EVIDENCE: &str = "anchor-A";

    /// A short, readable ladder for the tests: 60s base, 240s cap, so the rungs
    /// are 60 · 120 · 240 · 240 · … No wall-clock time is ever spent on these
    /// numbers; they are arithmetic the injected clock steps over.
    fn test_schedule() -> DormancySchedule {
        DormancySchedule::new(Duration::from_secs(60), Duration::from_secs(240))
    }

    /// Drive an entry through ladder rung `nth`, asserting the dormancy it is
    /// given is exactly its spread window for `(id, nth)` — and that the window
    /// sits in `[rung, min(1.5 × rung, cap)]`. Returns the instant it was
    /// re-admitted.
    ///
    /// `fresh` is the budget the entry holds on entry: `true` right after the
    /// first admit (or new evidence / `resolved()`), which still spends the
    /// full `MAX_RETRIES`; `false` right after a re-admission, which holds
    /// exactly ONE read — offered by the admit that re-admitted it and spent
    /// here by its execution receipt — so the next admit is `Exhausted`.
    fn assert_rung(
        ledger: &mut MissLedger,
        t: std::time::Instant,
        id: &str,
        evidence: &str,
        nth: u32,
        fresh: bool,
    ) -> std::time::Instant {
        let s = ledger.schedule;
        let rung = s.window_for(nth);
        let want = s.window_for_id(id, nth);
        assert!(
            want >= rung && want <= s.uncapped_rung(nth).mul_f64(1.5).min(s.cap),
            "rung {nth}: spread window {want:?} outside [{rung:?}, 1.5 × rung ∧ cap]"
        );
        if nth == 1 {
            assert_eq!(want, rung, "rung 1 is never spread");
        }
        if !fresh {
            ledger.read_executed(DORMANCY_STREAM, id);
        }
        if fresh {
            for attempt in 1..MAX_RETRIES {
                assert_eq!(
                    ledger.admit_at(t, DORMANCY_STREAM, id, evidence, false),
                    Admission::Retry,
                    "attempt {attempt} is still inside the fresh retry budget"
                );
            }
        }
        assert_eq!(
            ledger.admit_at(t, DORMANCY_STREAM, id, evidence, false),
            Admission::Exhausted,
            "budget spent against unchanged evidence — the dormancy clock starts here"
        );
        assert_eq!(
            ledger.admit_at(
                t + want - Duration::from_millis(1),
                DORMANCY_STREAM,
                id,
                evidence,
                false
            ),
            Admission::Exhausted,
            "still held one millisecond before the {want:?} window closes"
        );
        assert_eq!(
            ledger.admit_at(t + want, DORMANCY_STREAM, id, evidence, false),
            Admission::Retry,
            "re-admitted exactly when the {want:?} window closes"
        );
        t + want
    }

    #[test]
    fn dormancy_is_wall_clock_not_sweep_count() {
        // THE DEFECT. The predecessor counted 12 SWEEPS and called itself "~1h
        // at the default 300s tick"; the household mesh ticks every 30s, so the
        // designed hourly retry became one every ~7 minutes and the harness
        // measured a system production does not run. Sweeps must not move the
        // clock — only the clock moves the clock.
        let t0 = std::time::Instant::now();
        let mut ledger = MissLedger::with_schedule(test_schedule());
        assert_eq!(
            ledger.admit_at(t0, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Retry
        );
        for _ in 1..MAX_RETRIES {
            ledger.admit_at(t0, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false);
        }
        assert_eq!(
            ledger.admit_at(t0, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Exhausted
        );

        // 100 sweeps inside the window — eight times what the sweep-counted
        // ledger needed to re-admit, and at the mesh's 30s cadence nearly an
        // hour of ticks.
        for sweep in 0..100u64 {
            assert_eq!(
                ledger.admit_at(
                    t0 + Duration::from_millis(sweep),
                    DORMANCY_STREAM,
                    "row-1",
                    DORMANCY_EVIDENCE,
                    false
                ),
                Admission::Exhausted,
                "sweep {sweep} is inside the wall-clock window — sweeps do not spend it"
            );
        }
        assert_eq!(
            ledger.admit_at(
                t0 + test_schedule().window_for_id("row-1", 1),
                DORMANCY_STREAM,
                "row-1",
                DORMANCY_EVIDENCE,
                false
            ),
            Admission::Retry,
            "one sweep past the window re-admits — the clock is the only thing that does"
        );
    }

    #[test]
    fn dormancy_doubles_on_repeated_exhaustion_and_is_capped() {
        // An id exhausted against UNCHANGED evidence for the tenth time is not
        // as likely to resolve as one exhausted for the first, and at a flat
        // rate a stale set costs a settled node the same round-trips forever.
        // The ladder spends attention where it can still pay — and STOPS
        // lengthening at the cap, because exhaustion must stay temporary.
        let s = test_schedule();
        assert_eq!(
            s.window_for(1),
            Duration::from_secs(60),
            "first rung = base"
        );
        assert_eq!(s.window_for(2), Duration::from_secs(120));
        assert_eq!(s.window_for(3), Duration::from_secs(240));
        assert_eq!(s.window_for(4), Duration::from_secs(240), "capped, not 480");
        assert_eq!(s.window_for(40), Duration::from_secs(240), "still capped");

        // A cap below the base is clamped UP: a ceiling must never shorten the
        // first rung.
        let inverted = DormancySchedule::new(Duration::from_secs(60), Duration::from_secs(5));
        assert_eq!(inverted.window_for(1), Duration::from_secs(60));

        // And the same ladder end-to-end through `admit`, which is the surface
        // the reconcile arms actually call.
        let mut ledger = MissLedger::with_schedule(s);
        let t0 = std::time::Instant::now();
        assert_eq!(
            ledger.admit_at(t0, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Retry
        );
        let mut t = t0;
        for nth in 1..=4u32 {
            t = assert_rung(&mut ledger, t, "row-1", DORMANCY_EVIDENCE, nth, nth == 1);
        }
    }

    #[test]
    fn changed_evidence_re_admits_immediately_and_resets_the_ladder() {
        // The re-admission rule this cure must NOT weaken: exhaustion is about a
        // CLAIM, not an id. A peer advertising a different anchor is not the
        // thing we gave up on, so it re-admits at once — and it does not inherit
        // the patience we had run out of, so its ladder starts at rung 1.
        let mut ledger = MissLedger::with_schedule(test_schedule());
        let t0 = std::time::Instant::now();
        assert_eq!(
            ledger.admit_at(t0, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Retry
        );
        // Climb to the capped rung under anchor-A.
        let mut t = t0;
        for nth in 1..=3u32 {
            t = assert_rung(&mut ledger, t, "row-1", DORMANCY_EVIDENCE, nth, nth == 1);
        }
        // The re-admission held ONE read; once it is executed, the next admit
        // puts the id back DORMANT on the capped rung.
        ledger.read_executed(DORMANCY_STREAM, "row-1");
        assert_eq!(
            ledger.admit_at(t, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Exhausted
        );

        // New evidence, same instant: admitted NOW, not at window expiry.
        assert_eq!(
            ledger.admit_at(t, DORMANCY_STREAM, "row-1", "anchor-B", false),
            Admission::Retry,
            "a DIFFERENT advertised anchor is fresh evidence — ask about it now"
        );
        // ...and back on the FIRST rung: 60s, not the 240s it had climbed to.
        assert_rung(&mut ledger, t, "row-1", "anchor-B", 1, true);
    }

    #[test]
    fn exhaustion_is_never_permanent() {
        // A row the conductor cannot see today may be gossiped to it tomorrow.
        // The ladder lengthens, but it never becomes a write-off: at the cap the
        // id is STILL re-admitted, every cap period, for as long as the process
        // lives. `Admission::Exhausted`'s honesty clause depends on this.
        let mut ledger = MissLedger::with_schedule(test_schedule());
        let t0 = std::time::Instant::now();
        assert_eq!(
            ledger.admit_at(t0, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Retry
        );
        let mut t = t0;
        // Climb past the cap, then keep going: ten more full cap periods, each
        // of which must hand the id back.
        for nth in 1..=13u32 {
            t = assert_rung(&mut ledger, t, "row-1", DORMANCY_EVIDENCE, nth, nth == 1);
        }
        assert_eq!(
            ledger.tracked(DORMANCY_STREAM),
            1,
            "still tracked, still counted, still a gap — held back is never written off"
        );
    }

    #[test]
    fn a_zero_base_disables_dormancy_entirely() {
        // The documented OFF switch (MISS_DORMANCY_BASE_SECONDS=0): an exhausted
        // id is handed straight back, which is the pre-ledger every-sweep
        // behaviour. A lever that reports "off" must actually be off.
        let mut ledger =
            MissLedger::with_schedule(DormancySchedule::new(Duration::ZERO, Duration::ZERO));
        let t0 = std::time::Instant::now();
        for _ in 0..MAX_RETRIES {
            assert_eq!(
                ledger.admit_at(t0, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
                Admission::Retry
            );
        }
        for sweep in 0..10 {
            assert_eq!(
                ledger.admit_at(t0, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
                Admission::Retry,
                "sweep {sweep}: dormancy is disabled, so nothing is ever held back"
            );
        }
    }

    #[test]
    fn the_ledger_cap_still_fails_open() {
        // Past MISS_LEDGER_CAP a new id is admitted WITHOUT being recorded — the
        // pre-ledger behaviour, never a silent drop. The dormancy ladder must
        // not have turned that fail-open into a fail-closed: an unrecorded id
        // has no entry, so it has no dormancy and can never be held back.
        let mut ledger = MissLedger::with_schedule(test_schedule());
        let t0 = std::time::Instant::now();
        for n in 0..MISS_LEDGER_CAP {
            ledger.admit_at(
                t0,
                DORMANCY_STREAM,
                &format!("row-{n}"),
                DORMANCY_EVIDENCE,
                false,
            );
        }
        assert_eq!(ledger.tracked(DORMANCY_STREAM), MISS_LEDGER_CAP);
        for sweep in 0..10 {
            assert_eq!(
                ledger.admit_at(t0, DORMANCY_STREAM, "over-cap", DORMANCY_EVIDENCE, false),
                Admission::Retry,
                "sweep {sweep}: an id past the cap is retried, exactly as before the ledger"
            );
        }
        assert_eq!(
            ledger.tracked(DORMANCY_STREAM),
            MISS_LEDGER_CAP,
            "and it is still not recorded — the cap is a memory bound, not an admission rule"
        );
    }

    #[test]
    fn sweep_facts_make_the_dormant_arm_readable() {
        // The dormant arm used to be SILENT above `debug`. These are the facts
        // the REA roll-up line now carries, and the counter the rung labels feed.
        let mut ledger = MissLedger::with_schedule(test_schedule());
        let t0 = std::time::Instant::now();
        // Two ids exhausted 30s apart, so `dormant` and `longest_dormancy` have
        // something to tell apart.
        let exhaust = |ledger: &mut MissLedger, at, id| {
            for _ in 0..MAX_RETRIES {
                ledger.admit_at(at, DORMANCY_STREAM, id, DORMANCY_EVIDENCE, false);
            }
            assert_eq!(
                ledger.admit_at(at, DORMANCY_STREAM, id, DORMANCY_EVIDENCE, false),
                Admission::Exhausted
            );
        };
        exhaust(&mut ledger, t0, "row-1");
        exhaust(&mut ledger, t0 + Duration::from_secs(30), "row-2");

        let held = ledger.take_sweep_facts_at(t0 + Duration::from_secs(30), DORMANCY_STREAM);
        assert_eq!(held.dormant, 2, "both held");
        assert_eq!(held.readmitted, 0);
        assert_eq!(
            held.longest_dormancy,
            Duration::from_secs(30),
            "row-1 is the most patient one"
        );
        assert!(held.readmissions_by_rung.is_empty());

        // row-1's (spread) window closes; row-2 went dormant 30s later on a
        // window of at least the 60s rung, so it is still held.
        let w1 = test_schedule().window_for_id("row-1", 1);
        let w2 = test_schedule().window_for_id("row-2", 1);
        assert!(
            w1 - Duration::from_secs(30) < w2,
            "fixture: row-2 still held at t1"
        );
        let t1 = t0 + w1;
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Retry
        );
        let facts = ledger.take_sweep_facts_at(t1, DORMANCY_STREAM);
        assert_eq!(facts.readmitted, 1);
        assert_eq!(
            facts.readmissions_by_rung.get("1").copied(),
            Some(1),
            "the first rung is what lapsed"
        );
        assert_eq!(facts.dormant, 1, "row-2 is still inside its window");
        assert_eq!(facts.longest_dormancy, w1 - Duration::from_secs(30));

        // READ-AND-CLEAR: the counter is per-sweep or it double-counts.
        let after = ledger.take_sweep_facts_at(t1, DORMANCY_STREAM);
        assert_eq!(after.readmitted, 0);
        assert!(after.readmissions_by_rung.is_empty());
        assert_eq!(
            after.dormant, 1,
            "the dormant POPULATION is a level, not a flow — reading it does not drain it"
        );
    }

    /// Spend a fresh budget on `id` at `at` until it goes dormant.
    fn exhaust_fresh(ledger: &mut MissLedger, at: std::time::Instant, id: &str, evidence: &str) {
        for _ in 0..MAX_RETRIES {
            assert_eq!(
                ledger.admit_at(at, DORMANCY_STREAM, id, evidence, false),
                Admission::Retry
            );
        }
        assert_eq!(
            ledger.admit_at(at, DORMANCY_STREAM, id, evidence, false),
            Admission::Exhausted
        );
    }

    /// Exhaust a fresh budget, let rung 1 lapse, execute the one re-admission
    /// read, and send the id dormant on rung 2. Returns the instant rung 2
    /// started.
    fn reach_rung_two(
        ledger: &mut MissLedger,
        t0: std::time::Instant,
        id: &str,
    ) -> std::time::Instant {
        exhaust_fresh(ledger, t0, id, DORMANCY_EVIDENCE);
        let t1 = t0 + ledger.schedule.window_for_id(id, 1);
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, id, DORMANCY_EVIDENCE, false),
            Admission::Retry
        );
        ledger.read_executed(DORMANCY_STREAM, id);
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, id, DORMANCY_EVIDENCE, false),
            Admission::Exhausted
        );
        t1
    }

    #[test]
    fn a_local_refusal_does_not_spend_an_owed_read() {
        use crate::error::StorageError as E;
        let shed = E::Timeout(format!(
            "{}: no conductor permit",
            crate::conductor_admission::ADMISSION_SHED_MARKER
        ));
        let refusals = [
            shed,
            E::Conductor("conductor admission: permit pool closed".into()),
            E::NotFound("imagodei cell not provisioned in installed happ".into()),
            E::InvalidInput("invalid ActionHash 'x'".into()),
            E::Internal("conductor_writes: encode ActionHash: boom".into()),
        ];
        for err in &refusals {
            assert!(!conductor_was_asked(err), "{err} is a local refusal");
        }
        let asked = [
            E::Conductor("Zome call failed: Websocket error: Timeout".into()),
            E::Timeout(format!("{HEAL_SYNTHETIC_TIMEOUT_MARKER} 25s")),
            E::Serialization("decode ReaCommitmentOutput".into()),
        ];
        for err in &asked {
            assert!(
                conductor_was_asked(err),
                "{err} came back from the conductor"
            );
        }

        // Through the receipt seam the heal legs call: an admission refusal
        // keeps the read owed; an answered miss spends it.
        let s = test_schedule();
        let mut ledger = MissLedger::with_schedule(s);
        let t0 = std::time::Instant::now();
        for id in ["refused", "answered"] {
            exhaust_fresh(&mut ledger, t0, id, DORMANCY_EVIDENCE);
            assert_eq!(
                ledger.admit_at(t0 + s.base, DORMANCY_STREAM, id, DORMANCY_EVIDENCE, false),
                Admission::Retry
            );
        }
        let receipts = ledger.read_receipts();
        let refused: Result<Option<()>, E> = Err(E::Timeout(format!(
            "{}: no conductor permit",
            crate::conductor_admission::ADMISSION_SHED_MARKER
        )));
        receipt_read(&receipts, DORMANCY_STREAM, "refused", &refused);
        receipt_read(
            &receipts,
            DORMANCY_STREAM,
            "answered",
            &Ok::<Option<()>, E>(None),
        );
        ledger.absorb_receipts();
        let t1 = t0 + s.base;
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, "refused", DORMANCY_EVIDENCE, false),
            Admission::Retry,
            "never dispatched — still owed"
        );
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, "answered", DORMANCY_EVIDENCE, false),
            Admission::Exhausted
        );
    }

    #[test]
    fn a_re_admission_grants_one_read_then_dormancy_not_three() {
        // The 2026-10-12 burst: a lapse re-granted MAX_RETRIES, so every stale
        // id cost three conductor reads per window (Background
        // `get_rea_commitment` = 3 × re-admissions, exactly). A lapse asks one
        // question; one EXECUTED read answers it.
        let s = test_schedule();
        let mut ledger = MissLedger::with_schedule(s);
        let t0 = std::time::Instant::now();
        exhaust_fresh(&mut ledger, t0, "row-1", DORMANCY_EVIDENCE);
        let t1 = t0 + s.window_for_id("row-1", 1);
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, true),
            Admission::Retry,
            "the lapse re-admits for ONE read"
        );
        assert!(
            ledger.budget_spent(DORMANCY_STREAM, "row-1"),
            "that one read IS the last granted attempt — a divergent id is adjudicated on it"
        );
        assert_eq!(ledger.granted_reads(DORMANCY_STREAM, "row-1"), 1);
        ledger.read_executed(DORMANCY_STREAM, "row-1");
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, true),
            Admission::Exhausted,
            "once executed, a second read is NOT granted: straight back to dormancy"
        );
        let facts = ledger.take_sweep_facts_at(t1, DORMANCY_STREAM);
        assert_eq!(
            facts.readmitted, 1,
            "one re-admission booked, so reads = re-admissions"
        );
        assert_eq!(facts.dormant, 1);
        // ...and it is now held for rung 2's spread window, the arithmetic unchanged.
        let t2 = t1 + s.window_for_id("row-1", 2);
        assert_eq!(
            ledger.admit_at(
                t2 - Duration::from_millis(1),
                DORMANCY_STREAM,
                "row-1",
                DORMANCY_EVIDENCE,
                false
            ),
            Admission::Exhausted
        );
        assert_eq!(
            ledger.admit_at(t2, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Retry
        );
    }

    #[test]
    fn a_shed_re_admission_read_keeps_its_allowance_until_executed() {
        // Codex FIX FIRST: spending the allowance at ADMISSION let a shed read
        // (leg budget / circuit, batch `unattempted`, or a plan dropped by
        // SkipInFlight) turn a lapse into zero reads and a fresh dormancy.
        let s = test_schedule();
        let mut ledger = MissLedger::with_schedule(s);
        let t0 = std::time::Instant::now();
        exhaust_fresh(&mut ledger, t0, "row-1", DORMANCY_EVIDENCE);
        exhaust_fresh(&mut ledger, t0, "row-2", DORMANCY_EVIDENCE);
        let t1 = t0 + s.base;
        for id in ["row-1", "row-2"] {
            assert_eq!(
                ledger.admit_at(t1, DORMANCY_STREAM, id, DORMANCY_EVIDENCE, false),
                Admission::Retry
            );
        }
        // Sweep N: the heal leg executes row-1 and SHEDS row-2 (still pending).
        let receipts = ledger.read_receipts();
        receipts.executed(DORMANCY_STREAM, "row-1");
        receipts.executed(DORMANCY_STREAM, "not-owed");
        ledger.absorb_receipts();
        // Sweep N+1: the shed id is STILL admitted, the executed one is not.
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, "row-2", DORMANCY_EVIDENCE, false),
            Admission::Retry,
            "shed, not executed — the allowance is held"
        );
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Exhausted,
            "executed — the allowance is spent, back to dormancy"
        );
        // A dropped plan reports nothing: row-2 stays owed across many sweeps,
        // booked as ONE re-admission, never re-counted.
        drop(ledger.read_receipts());
        ledger.absorb_receipts();
        for _ in 0..5 {
            assert_eq!(
                ledger.admit_at(t1, DORMANCY_STREAM, "row-2", DORMANCY_EVIDENCE, false),
                Admission::Retry
            );
        }
        assert_eq!(
            ledger.take_sweep_facts_at(t1, DORMANCY_STREAM).readmitted,
            2
        );
        // The executed read is what spends it.
        let receipts = ledger.read_receipts();
        receipts.executed(DORMANCY_STREAM, "row-2");
        ledger.absorb_receipts();
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, "row-2", DORMANCY_EVIDENCE, false),
            Admission::Exhausted
        );
        // Receipts only ever name OWED ids: nothing is owed now, so a settled
        // fresh-budget id is not reported.
        let receipts = ledger.read_receipts();
        receipts.executed(DORMANCY_STREAM, "row-3");
        receipts.replayed(DORMANCY_STREAM, "row-3");
        assert!(receipts.sink.lock().unwrap().is_empty());
    }

    #[test]
    fn fresh_evidence_after_a_re_admission_grants_the_full_budget() {
        let s = test_schedule();
        let mut ledger = MissLedger::with_schedule(s);
        let t0 = std::time::Instant::now();
        exhaust_fresh(&mut ledger, t0, "row-1", DORMANCY_EVIDENCE);
        let t1 = t0 + s.window_for_id("row-1", 1);
        assert_eq!(
            ledger.admit_at(t1, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Retry
        );
        // New evidence while the one read is still owed: a full MAX_RETRIES.
        exhaust_fresh(&mut ledger, t1, "row-1", "anchor-B");
        assert_eq!(ledger.granted_reads(DORMANCY_STREAM, "row-1"), MAX_RETRIES);
        // And `resolved()` then a relapse is a clean, full budget too.
        ledger.resolved(DORMANCY_STREAM, "row-1");
        exhaust_fresh(&mut ledger, t1, "row-1", "anchor-B");
    }

    #[test]
    fn dormancy_spread_is_deterministic_bounded_capped_and_spares_rung_one() {
        let s = test_schedule();
        let mut rung_two = std::collections::HashSet::new();
        for n in 0..200 {
            let id = format!("uhCEk-commitment-{n}");
            assert_eq!(
                s.window_for_id(&id, 1),
                s.base,
                "{id}: rung 1 is exactly the base — the first-rung contract is unchanged"
            );
            rung_two.insert(s.window_for_id(&id, 2));
            for nth in 1..=6u32 {
                let w = s.window_for_id(&id, nth);
                assert_eq!(w, s.window_for_id(&id, nth), "pure in (id, rung)");
                let rung = s.window_for(nth);
                assert!(w >= rung, "{id} rung {nth}: never SHORTER than the rung");
                assert!(
                    w <= s.uncapped_rung(nth).mul_f64(1.5),
                    "{id} rung {nth}: at most +50%"
                );
                assert!(w <= s.cap, "{id} rung {nth}: the cap stays the ceiling");
            }
            assert!(dormancy_spread_permille(&id, 2) <= 500);
        }
        assert!(
            rung_two.len() > 50,
            "rung 2 IS spread: {} distinct windows",
            rung_two.len()
        );
        // Spread can push a rung INTO the cap; the label still names the rung
        // it went dormant on, not `capped` (keeps the series' meaning).
        let tight = DormancySchedule::new(Duration::from_secs(60), Duration::from_secs(121));
        let id = (0..1000)
            .map(|n| format!("row-{n}"))
            .find(|id| tight.window_for_id(id, 2) == tight.cap)
            .expect("some id spreads into the cap");
        let mut ledger = MissLedger::with_schedule(tight);
        let t0 = std::time::Instant::now();
        let t1 = reach_rung_two(&mut ledger, t0, &id);
        let _ = ledger.take_sweep_facts_at(t1, DORMANCY_STREAM);
        assert_eq!(
            ledger.admit_at(
                t1 + tight.cap,
                DORMANCY_STREAM,
                &id,
                DORMANCY_EVIDENCE,
                false
            ),
            Admission::Retry
        );
        let facts = ledger.take_sweep_facts_at(t1 + tight.cap, DORMANCY_STREAM);
        assert_eq!(facts.readmissions_by_rung.get("2").copied(), Some(1));
        // The OFF switch is still off: zero base, zero window, whatever the spread.
        let off = DormancySchedule::new(Duration::ZERO, Duration::ZERO);
        assert_eq!(off.window_for_id(&id, 3), Duration::ZERO);
    }

    #[test]
    fn a_cohort_that_went_dormant_together_lapses_spread() {
        // 128 ids discovered in one sweep exhaust in one sweep, lapse rung 1
        // together (rung 1 is unspread by contract) and go dormant on rung 2 in
        // the same instant. On identical windows they would lapse rung 2 in one
        // instant — the measured burst.
        let s = test_schedule();
        let mut ledger = MissLedger::with_schedule(s);
        let t0 = std::time::Instant::now();
        let ids: Vec<String> = (0..128).map(|n| format!("uhCEk-stale-{n}")).collect();
        let t1 = ids
            .iter()
            .map(|id| reach_rung_two(&mut ledger, t0, id))
            .max()
            .unwrap();
        let lapses: Vec<Duration> = ids.iter().map(|id| s.window_for_id(id, 2)).collect();
        let (min, max) = (*lapses.iter().min().unwrap(), *lapses.iter().max().unwrap());
        assert!(
            max - min > s.base.mul_f64(0.3),
            "cohort lapses spread over {:?}, want > 0.3 × base",
            max - min
        );
        // And the ledger honours each id's own window: at the earliest lapse
        // only part of the cohort is re-admitted.
        let readmitted = ids
            .iter()
            .filter(|id| {
                ledger.admit_at(t1 + min, DORMANCY_STREAM, id, DORMANCY_EVIDENCE, false)
                    == Admission::Retry
            })
            .count();
        assert!(
            readmitted >= 1 && readmitted < ids.len() / 2,
            "readmitted {readmitted}"
        );
    }

    #[test]
    fn the_rung_label_vocabulary_is_closed_and_names_the_ceiling() {
        // Bounded label cardinality, and `capped` must win over the rung number
        // so an operator can read "this id has settled onto the ceiling" off one
        // series rather than inferring it from a rung that keeps climbing.
        let cap = Duration::from_secs(240);
        assert_eq!(readmission_rung_label(1, Duration::from_secs(60), cap), "1");
        assert_eq!(
            readmission_rung_label(2, Duration::from_secs(120), cap),
            "2"
        );
        assert_eq!(readmission_rung_label(3, cap, cap), "capped");
        assert_eq!(
            readmission_rung_label(9, Duration::from_secs(60), cap),
            "5+",
            "an uncapped rung past 4 folds into one label, never its own series"
        );
    }

    #[test]
    fn a_resolved_id_leaves_the_ledger_with_a_clean_budget() {
        // A row that heals and later relapses must not inherit the old budget —
        // the relapse is new work, not a continuation. Extended for the ladder:
        // it must not inherit the RUNG either, or a row that healed once and
        // relapsed would be held back for a day on its first miss.
        let mut ledger = MissLedger::with_schedule(test_schedule());
        let t0 = std::time::Instant::now();
        assert_eq!(
            ledger.admit_at(t0, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Retry
        );
        let mut t = t0;
        for nth in 1..=3u32 {
            t = assert_rung(&mut ledger, t, "row-1", DORMANCY_EVIDENCE, nth, nth == 1);
        }
        ledger.resolved(DORMANCY_STREAM, "row-1");
        assert_eq!(ledger.tracked(DORMANCY_STREAM), 0);
        assert_eq!(
            ledger.admit_at(t, DORMANCY_STREAM, "row-1", DORMANCY_EVIDENCE, false),
            Admission::Retry,
            "a relapsed row starts from a clean budget"
        );
        assert_rung(&mut ledger, t, "row-1", DORMANCY_EVIDENCE, 1, true);
    }

    #[test]
    fn ledger_streams_do_not_share_budgets() {
        // The three arms carry disjoint id spaces; a content id and a REA id
        // that happen to collide must not spend each other's retries.
        let mut ledger = MissLedger::new();
        for _ in 0..=MAX_RETRIES {
            ledger.admit("content", "shared-id", "anchor-A", false);
        }
        assert_eq!(
            ledger.admit("content", "shared-id", "anchor-A", false),
            Admission::Exhausted
        );
        assert_eq!(
            ledger.admit("rea", "shared-id", "anchor-A", false),
            Admission::Retry,
            "another stream's exhaustion must not bleed across"
        );
    }

    // ── A2: MissLedger persistent known-gap / known-divergent tracking ──────

    #[test]
    fn a_divergent_admit_counts_toward_divergent_tracked_not_plain_tracked() {
        let mut ledger = MissLedger::new();
        ledger.admit("content", "row-divergent", "anchor-A", true);
        assert_eq!(ledger.tracked("content"), 1, "the id is known either way");
        assert_eq!(
            ledger.divergent_tracked("content"),
            1,
            "admitted as divergent this sweep"
        );
    }

    #[test]
    fn resolved_drains_a_divergent_entry_from_both_tracked_counts() {
        let mut ledger = MissLedger::new();
        ledger.admit("content", "row-divergent", "anchor-A", true);
        ledger.resolved("content", "row-divergent");
        assert_eq!(ledger.tracked("content"), 0);
        assert_eq!(
            ledger.divergent_tracked("content"),
            0,
            "a resolved id must drain out of the divergent count too, not just the total"
        );
    }

    #[test]
    fn a_gap_only_admit_counts_in_tracked_but_not_divergent_tracked() {
        let mut ledger = MissLedger::new();
        ledger.admit("content", "row-gap", "anchor-A", false);
        assert_eq!(ledger.tracked("content"), 1);
        assert_eq!(
            ledger.divergent_tracked("content"),
            0,
            "a plain absence gap must never inflate the divergent count — the two \
             gauges partition the tracked set"
        );
    }

    #[test]
    fn an_id_upgrades_from_gap_to_divergent_on_re_admit_under_the_same_evidence() {
        // Same peer claim, later sweep: a local anchor lands and the id is
        // reclassified divergent. The ledger must pick that up without the
        // evidence changing (a NEW claim already resets everything, including
        // `divergent` — this covers the SAME-evidence path).
        let mut ledger = MissLedger::new();
        ledger.admit("content", "row-1", "anchor-A", false);
        assert_eq!(ledger.divergent_tracked("content"), 0, "still just a gap");

        ledger.admit("content", "row-1", "anchor-A", true);
        assert_eq!(
            ledger.divergent_tracked("content"),
            1,
            "the SAME id, same evidence, upgraded to divergent this sweep"
        );

        // Never silently downgrades back under the same evidence.
        ledger.admit("content", "row-1", "anchor-A", false);
        assert_eq!(
            ledger.divergent_tracked("content"),
            1,
            "a divergence the ledger already knows about must not quietly downgrade \
             under unchanged evidence"
        );
    }

    #[test]
    fn new_evidence_reclassifies_the_divergent_bit_from_scratch() {
        let mut ledger = MissLedger::new();
        ledger.admit("content", "row-1", "anchor-A", true);
        assert_eq!(ledger.divergent_tracked("content"), 1);

        // A DIFFERENT peer claim resets the entry entirely — including divergent.
        ledger.admit("content", "row-1", "anchor-B", false);
        assert_eq!(
            ledger.divergent_tracked("content"),
            0,
            "new evidence is a fresh claim, reclassified from scratch"
        );
    }

    #[tokio::test]
    async fn a_sweep_that_abandoned_every_gap_is_caught_up_but_not_converged() {
        // The live beta shape from the other end: healedTotal stays 0 across
        // sweeps while gaps exhaust their retry budget. caught_up flips true;
        // converged must not.
        let state = ProjectionReconcileState::new();
        state
            .publish_sweep(
                GapCounts {
                    pending: 0,
                    completed: 0,
                    failed: 61,
                    caught_up: true,
                    exhausted: 61,
                    converged: false,
                },
                3,
                0,
                0,
                true,
            )
            .await;

        let s = state.status().await;
        assert!(s.caught_up);
        assert_eq!(s.exhausted, 61);
        assert_eq!(
            s.healed_total, 0,
            "22 sweeps, healedTotal 0 — the live shape"
        );
        assert!(!s.converged);
    }

    #[test]
    fn status_serializes_converged_and_exhausted_as_camel_case() {
        // Wire contract: p2p-status-view.schema.json sets
        // additionalProperties:false on projectionReconcile, so these names
        // must match the schema exactly or the contract test rejects them.
        let s = ProjectionReconcileStatus {
            exhausted: 61,
            converged: false,
            ..Default::default()
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["exhausted"], serde_json::json!(61));
        assert_eq!(v["converged"], serde_json::json!(false));
    }

    #[test]
    fn heal_decision_covers_bridge_and_single_flight() {
        // Bridge up, nothing running → spawn the heal leg this tick.
        assert_eq!(heal_decision(true, false), HealAction::Spawn);
        // Bridge up, a heal already in flight → skip (single-flight; discovery ran).
        assert_eq!(heal_decision(true, true), HealAction::SkipInFlight);
        // Bridge down → defer heal regardless of the in-flight flag (nothing to
        // spawn without a conductor); discovery still ran.
        assert_eq!(heal_decision(false, false), HealAction::SkipNoBridge);
        assert_eq!(heal_decision(false, true), HealAction::SkipNoBridge);
    }

    #[test]
    fn digest_advertisement_requires_both_rollout_enablement_and_green_corpus() {
        use crate::db::content_diesel::HeadCorpusDigestReadiness;

        let amber = HeadCorpusDigestReadiness::Amber { pending: 17 };
        let ready = HeadCorpusDigestReadiness::Ready {
            digest: "sha256:ready".to_string(),
            total: 3_469,
        };

        assert_eq!(advertised_head_corpus_digest(false, &amber), None);
        assert_eq!(advertised_head_corpus_digest(false, &ready), None);
        assert_eq!(advertised_head_corpus_digest(true, &amber), None);
        assert_eq!(
            advertised_head_corpus_digest(true, &ready).as_deref(),
            Some("sha256:ready"),
            "the additive field opens only in the enabled+fully-witnessed corner"
        );
    }

    // ── MISSING-class adoption routing (2026-08-01) ─────────────────────────

    /// A conductor-missing row with a peer-advertised declaration must reach the
    /// adopt arm; without a hint there is nothing to adopt FROM.
    #[test]
    fn a_conductor_missing_row_routes_to_adopt_exactly_when_a_peer_declares() {
        assert!(
            conductor_missing_should_route_to_adopt(true),
            "a peer declaring a head for an id our conductor cannot resolve is precisely the \
             adopt case — there is nothing local to prefer"
        );
        assert!(
            !conductor_missing_should_route_to_adopt(false),
            "no peer declaration ⇒ nothing to adopt FROM; the row stays a ghost candidate"
        );
    }

    /// The routing predicate must NOT inherit the timeout arm's transience
    /// condition.
    ///
    /// `Ok(None)` is an ANSWER (the conductor looked and holds no chain), not a
    /// failure to answer — so there is no transient/non-transient axis to gate
    /// on, and gating on one would silently drop the largest heal-outcome class
    /// back out of adoption.
    #[test]
    fn missing_routing_is_not_gated_on_transience_the_way_timeout_routing_is() {
        // Timeout routing needs BOTH transience and a hint...
        assert!(timeout_should_route_to_adopt(true, true));
        assert!(!timeout_should_route_to_adopt(false, true));
        // ...missing routing needs only the hint, because the conductor ANSWERED.
        assert!(conductor_missing_should_route_to_adopt(true));
    }

    /// Regression guard for the hole itself: the conductor-missing arm must
    /// actually CALL the routing predicate.
    ///
    /// Before this, `Ok(None)` reached adoption only indirectly via
    /// `witness_ghost_anchors`, which first narrows candidates with
    /// `anchored_content_reaches_for_ids` — i.e. to rows that already CLAIM an
    /// anchor (guarded by `content_diesel`'s
    /// `anchored_content_reaches_for_ids_selects_only_the_ghost_candidate_class`).
    /// A conductor-missing row with a NULL `dht_anchor_hash` — the dominant
    /// `ContentGap::AnchorGap` class — was filtered straight back out and went to
    /// `witness_bootstrap`'s AUTHOR path instead: the exact self-election
    /// adopt-before-author exists to prevent, on the class most likely to have a
    /// peer already holding the crown.
    ///
    /// Delete the routing call from the arm and this fails.
    #[test]
    fn the_conductor_missing_arm_is_wired_to_the_adopt_list() {
        let src = include_str!("projection_reconcile.rs");
        let start = src
            .find("GHOST-ANCHOR CANDIDATE")
            .expect("the conductor-missing arm's marker comment must exist");
        let arm = &src[start..];
        let end = arm
            .find("HealOutcomeKind::Missing")
            .expect("the missing arm must still count its outcome");
        let arm = &arm[..end];
        assert!(
            arm.contains("conductor_missing_should_route_to_adopt"),
            "the conductor-missing arm must consult the adopt-routing predicate"
        );
        assert!(
            arm.contains("adopt_candidates.push"),
            "a routed conductor-missing row must land on the adopt list, which run_heal drains \
             BEFORE either authoring sweep"
        );
        assert!(
            arm.contains("tracker.mark_failed"),
            "routing must not fake a heal — the row stays mark_failed, exactly as the timeout \
             route does"
        );
    }

    // ── caught_up WIRING (the class the hand-rolled arm helper below missed) ─

    /// WIRING test over a REAL [`GapTracker`] driven through the content-heal
    /// drain: discover → resolve every gap → end-of-arm `update_caught_up()`.
    ///
    /// ## The defect this pins
    ///
    /// `GapTracker::caught_up` DEFAULTS to false and `enqueue_missing` only ever
    /// sets it FALSE — `update_caught_up()` is the one and only thing in the
    /// machine that can set it true. Only `heal_rea` called it. That was
    /// invisible while `publish_sweep` received the REA arm's counts alone, and
    /// became load-bearing the moment `fold_arm_counts` started ANDing the other
    /// arms' bits in: a structurally-false `caught_up` from content/collectives
    /// would pin the published `caughtUp` false FOREVER — `/health`'s
    /// `p2p.caughtUp` could never read true again, and the a2o head-convergence
    /// scenario asserting it would be unpassable by construction.
    ///
    /// The F-D tests below build `GapCounts` by hand, which cannot see this:
    /// a hand-rolled struct sets `caught_up` from a rule the real tracker does
    /// not implement. Hence a real tracker here.
    ///
    /// Regression guard: delete `tracker.update_caught_up()` from the end of
    /// `heal_content` and the fold assertion at the bottom fails.
    #[test]
    fn a_drained_content_arm_reports_caught_up_through_a_real_tracker() {
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(vec!["a".into(), "b".into(), "c".into()]);
        assert!(
            !tracker.counts().caught_up,
            "precondition: discovery leaves the arm not-caught-up"
        );

        // Drive the drain exactly as `heal_content` does: every pending row ends
        // as either a resolution or a failure.
        tracker.mark_completed("a"); // Stamped
        tracker.mark_completed("b"); // Refreshed / SkippedDeclared — resolved in-sweep
        tracker.mark_failed("c"); // conductor Ok(None) — mark_failed drains pending
        assert!(
            !tracker.counts().caught_up,
            "the flag is still false until the END-OF-ARM update — nothing in \
             mark_completed/mark_failed sets it"
        );

        tracker.update_caught_up();
        let counts = tracker.counts();
        assert!(
            counts.caught_up,
            "a drained arm must report caught_up — this is the ONLY call that can set it true"
        );
        assert_eq!(counts.pending, 0);

        // And the fold must carry it through rather than pin it false.
        let folded = fold_arm_counts(&[counts, counts, counts]);
        assert!(
            folded.caught_up,
            "three drained arms fold to caught_up; if ANY arm skips its end-of-arm update its \
             structurally-false bit pins the whole sweep false forever"
        );
    }

    /// Generic wiring guard: EVERY heal arm must end with the update, including
    /// arms added later.
    ///
    /// Regression guard: delete the call from `heal_content` or
    /// `heal_collectives` and this names the offending arm.
    #[test]
    fn every_heal_arm_ends_with_update_caught_up() {
        let src = include_str!("projection_reconcile.rs");
        for arm in ["heal_rea", "heal_content", "heal_collectives"] {
            let start = src
                .find(&format!("async fn {arm}("))
                .unwrap_or_else(|| panic!("{arm} must exist"));
            // Bound the scan at the arm's own outcome-struct construction, which
            // is the last statement of every arm.
            let body = &src[start..];
            let end = body
                .find("\n}\n")
                .unwrap_or_else(|| panic!("{arm} must have a body"));
            assert!(
                body[..end].contains("tracker.update_caught_up()"),
                "{arm} must call tracker.update_caught_up() at end-of-arm — without it the arm \
                 publishes a structurally-false caught_up that the sweep fold ANDs into a \
                 permanently-false /health p2p.caughtUp"
            );
        }
    }

    // ── F-D: sweep-level convergence folding ────────────────────────────────

    fn arm_counts(pending: usize, exhausted: usize, completed: usize) -> GapCounts {
        GapCounts {
            pending,
            completed,
            failed: 0,
            caught_up: pending == 0,
            exhausted,
            converged: pending == 0 && exhausted == 0,
        }
    }

    /// The defect F-D closes: `publish_sweep` received the REA arm's counts
    /// ALONE, so a content backlog of thousands of un-healed gaps could not move
    /// `converged` in either direction.
    ///
    /// Regression guard: fold only the REA arm (the pre-fix shape) and this
    /// fails — `converged` comes back `true` with content work outstanding.
    #[test]
    fn content_pending_blocks_convergence_even_when_rea_is_clean() {
        let rea = arm_counts(0, 0, 12);
        let content = arm_counts(2771, 0, 3);
        let collectives = arm_counts(0, 0, 0);

        let folded = fold_arm_counts(&[rea, content, collectives]);

        assert!(
            rea.converged,
            "precondition: the REA arm alone would have reported convergence"
        );
        assert!(
            !folded.converged,
            "an arm with 2771 pending gaps must defeat convergence — that arm carries the \
             fleet's real work and was previously invisible to this gauge"
        );
        assert_eq!(folded.pending, 2771, "pending sums across arms");
        assert_eq!(folded.completed, 15, "completed sums across arms");
        assert!(
            !folded.caught_up,
            "the sweep is not over while work remains"
        );
    }

    /// Symmetric for the third arm, so collectives cannot be the silent one next.
    #[test]
    fn collectives_pending_blocks_convergence_too() {
        let folded = fold_arm_counts(&[
            arm_counts(0, 0, 1),
            arm_counts(0, 0, 1),
            arm_counts(4, 0, 0),
        ]);
        assert!(!folded.converged);
        assert_eq!(folded.pending, 4);
    }

    /// Abandoned-at-max-retries rows are genuinely undone work and must keep
    /// blocking — on EVERY arm, exactly as they already did for REA. This is the
    /// leg the fold must never relax.
    #[test]
    fn per_sweep_exhaustion_still_blocks_convergence_on_every_arm() {
        let folded = fold_arm_counts(&[
            arm_counts(0, 0, 5),
            arm_counts(0, 7, 0),
            arm_counts(0, 0, 0),
        ]);
        assert_eq!(folded.pending, 0, "nothing is still in flight");
        assert_eq!(folded.exhausted, 7);
        assert!(
            !folded.converged,
            "gaps abandoned at max_retries healed nothing — caught_up, never converged"
        );
    }

    /// The SET-ASIDE classes must not block, and the fold gets that for free:
    /// a cross-sweep `MissLedger` exhaustion is held back at DISCOVERY, so an
    /// adjudicated id never enters any arm's tracker and cannot appear in
    /// `pending` or `exhausted`. It stays visible on `..._exhausted` instead.
    #[test]
    fn ledger_adjudicated_ids_are_set_aside_and_do_not_block_convergence() {
        let mut ledger = MissLedger::new();
        let mut tracker = GapTracker::new(MAX_RETRIES);
        // Spend the id's budget against unchanged evidence.
        for _ in 0..MAX_RETRIES {
            assert_eq!(
                ledger.admit(
                    PROJECTION_INVENTORY_TABLE_CONTENT,
                    "stuck",
                    "anchor-a",
                    false
                ),
                Admission::Retry
            );
        }
        let verdict = ledger.admit(
            PROJECTION_INVENTORY_TABLE_CONTENT,
            "stuck",
            "anchor-a",
            false,
        );
        assert_eq!(verdict, Admission::Exhausted, "budget spent");

        // Discovery admits ONLY the non-exhausted ids, so the adjudicated one
        // never reaches the tracker.
        tracker.discover(vec![]);
        tracker.update_caught_up();
        let folded = fold_arm_counts(&[tracker.counts()]);
        assert_eq!(folded.pending, 0);
        assert_eq!(folded.exhausted, 0);
        assert!(
            folded.converged,
            "an id the ledger adjudicated is set aside (visible on the exhausted gauge), not \
             counted as outstanding work"
        );
    }

    /// A fully-drained sweep still converges — the fold must not be a one-way
    /// ratchet to false.
    #[test]
    fn a_sweep_with_every_arm_drained_still_converges() {
        let folded = fold_arm_counts(&[
            arm_counts(0, 0, 3),
            arm_counts(0, 0, 900),
            arm_counts(0, 0, 2),
        ]);
        assert!(folded.converged);
        assert!(folded.caught_up);
        assert_eq!(folded.completed, 905);
    }

    /// Folding an empty arm list is the identity (converged), so a sweep that
    /// somehow ran no arms is not reported as broken.
    #[test]
    fn folding_no_arms_is_the_converged_identity() {
        let folded = fold_arm_counts(&[]);
        assert!(folded.converged);
        assert!(folded.caught_up);
        assert_eq!(folded.pending, 0);
    }

    /// End-to-end at the published-status level: content pending must reach
    /// `/p2p/status` and `elohim_projection_reconcile_converged` as a false.
    #[tokio::test]
    async fn published_status_reports_content_work_as_unconverged() {
        let state = ProjectionReconcileState::new();
        let folded = fold_arm_counts(&[
            arm_counts(0, 0, 1),
            arm_counts(2771, 0, 0),
            arm_counts(0, 0, 0),
        ]);
        // No unadjudicated divergence: the ONLY thing left is the content gaps.
        state.publish_sweep(folded, 6, 1245, 1245, true).await;

        let status = state.status().await;
        assert_eq!(
            status.pending, 2771,
            "the content arm's work is on the wire"
        );
        assert!(
            !status.converged,
            "converged must be false while an arm still holds un-healed gaps"
        );
        assert!(
            !status.caught_up,
            "caught_up follows the same fold — publishing a summed pending beside an un-folded \
             caught_up would let the two disagree on one surface"
        );
    }

    #[test]
    fn ghost_witness_classifier_is_conductor_miss_intersect_anchored() {
        // The ghost class is the INTERSECTION of two independently-owned facts,
        // and neither alone is sufficient:
        //   - the own conductor could not resolve the id (`Ok(None)`), and
        //   - the local row CLAIMS a dht_anchor_hash.
        // This test locks the classifier's shape at the seam where the two meet
        // (the SQL half is proved by
        // `anchored_content_reaches_for_ids_selects_only_the_ghost_candidate_class`).
        // Only `Ok(None)` may enter the candidate list: a resolvable id — whether
        // canonical or a root-author fallback — is healed, never re-authored, so a
        // row that has genuinely adopted a canonical head can never be re-rooted
        // underneath it.
        let classify = |resolved: Option<bool>| resolved.is_none();
        assert!(classify(None), "conductor miss is the only candidate arm");
        assert!(
            !classify(Some(true)),
            "a CANONICAL answer heals — it must never be re-authored"
        );
        assert!(
            !classify(Some(false)),
            "a FALLBACK answer still proves a local chain exists — not a ghost"
        );
    }

    /// The exact live trace the GapFill self-election guard exists to stop.
    ///
    /// Cross-root id NULL-anchored on peer B at boot → the re-anchor sweep
    /// authors a non-declaring root (correct) → P2P comes up → discovery
    /// classifies the id Divergent against peer A's anchor → `heal_content` runs
    /// FIRST in `run_heal`, ahead of both pre-flight-guarded sweeps → B's
    /// conductor cannot resolve A's canonical link across the gossip gap, so it
    /// answers `canonical == false` with B's OWN fallback root.
    ///
    /// Without the guard, `GapFill` fills the undeclared row with B's own root
    /// and the divergence becomes PERMANENT and QUIET: the row is anchored (so
    /// the re-anchor sweep skips it), conductor-resolvable (so the ghost sweep
    /// skips it), and `decide_head_action` answers `Hold` forever, with
    /// `elohim_content_head_adopted_total` flat.
    #[test]
    fn gapfill_refuses_to_self_elect_over_a_peers_declaration() {
        assert!(
            gapfill_would_self_elect(
                false, // own conductor answered with its own fallback root
                true,  // peer A advertises a real declaration
                None,  // this row carries no declaration yet
            ),
            "a non-canonical answer must NOT crown this node's own root on an \
             undeclared row while a peer advertises a declaration — that write is \
             terminal and removes the row from every adopt path"
        );
    }

    // ── B4: RC-4 non-narrowing reach guard (pure predicate) ──────────────────

    #[test]
    fn a_scoped_incoming_reach_over_a_safe_local_reach_narrows() {
        assert!(
            reach_patch_would_narrow(Some("community"), "private"),
            "distribution-safe local, scoped incoming — the exact RC-4 trap"
        );
    }

    #[test]
    fn a_safe_to_safe_reach_never_narrows() {
        for local in ["community", "public", "commons"] {
            for incoming in ["community", "public", "commons"] {
                assert!(
                    !reach_patch_would_narrow(Some(local), incoming),
                    "both distribution-safe: no narrowing risk ({local} -> {incoming})"
                );
            }
        }
    }

    #[test]
    fn a_scoped_local_reach_is_never_reported_as_narrowed() {
        // The local row was already scoped — there is nothing distribution-safe
        // to protect, so an equally-scoped (or differently-scoped) incoming
        // answer is not a narrowing HEAL introduced.
        assert!(!reach_patch_would_narrow(Some("private"), "private"));
        assert!(!reach_patch_would_narrow(Some("trusted"), "intimate"));
    }

    #[test]
    fn an_unknown_local_reach_never_narrows() {
        // No local row known (missing, or the lookup failed) — conservative in
        // the sense that it never GUESSES a narrowing risk it cannot prove; the
        // patch proceeds exactly as it did before this guard existed.
        assert!(!reach_patch_would_narrow(None, "private"));
    }

    // ── B4: RC-4 non-narrowing reach guard (end-to-end through heal_content_one) ──

    /// A minimal `ContentHeadWire` through its real `Deserialize` impl (same
    /// pattern as `head_adoption::tests::wire`) — the fixture cannot drift from
    /// the wire shape by construction.
    fn content_head_wire(
        id: &str,
        action_hash: &str,
        reach: &str,
    ) -> crate::services::conductor_writes::ContentHeadWire {
        serde_json::from_value(serde_json::json!({
            "content_id": id,
            "head_action_hash": action_hash,
            "declared_at": 1_700_000_000_000_000i64,
            "canonical": false,
            "content": {
                "id": id,
                "content_type": "concept",
                "title": "t",
                "description": "d",
                "content_format": "markdown",
                "reach": reach,
            },
        }))
        .expect("ContentHeadWire fixture must deserialize")
    }

    fn seed_content_row(pool: &DbPool, ctx: &crate::db::AppContext, id: &str, reach: &str) {
        let mut conn = pool.get().expect("test pool connection");
        let input: crate::db::content_diesel::CreateContentInput =
            serde_json::from_value(serde_json::json!({
                "id": id,
                "title": "t",
                "reach": reach,
            }))
            .expect("CreateContentInput fixture must deserialize");
        crate::db::content_diesel::create_content(&mut conn, ctx, input).expect("seed content row");
    }

    #[test]
    fn heal_content_one_drops_a_narrowing_reach_and_still_stamps_the_head() {
        let pool = crate::test_util::test_pool();
        let ctx = crate::db::AppContext::new("lamad");
        seed_content_row(&pool, &ctx, "rc4-narrow", "community");

        // Incoming conductor answer carries a SCOPED reach over a
        // distribution-safe local row — the exact RC-4 trap.
        let head = content_head_wire("rc4-narrow", "uhCkk-rc4-narrow-head", "private");
        let outcome = project_authenticated_content_head(&head, &pool, &ctx)
            .expect("authenticated projection succeeds");
        assert!(
            matches!(outcome, crate::db::content_diesel::StampOutcome::Stamped),
            "the head still stamps despite the dropped reach field: {outcome:?}"
        );

        let mut conn = pool.get().unwrap();
        let row = crate::db::content_diesel::get_content(
            &mut conn,
            &ctx,
            "rc4-narrow",
            crate::db::content_diesel::MinTrust::Invisible,
        )
        .unwrap()
        .expect("row exists");
        assert_eq!(
            row.reach, "community",
            "heal must NOT narrow a distribution-safe reach"
        );
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-rc4-narrow-head"),
            "the head field is untouched by the reach guard"
        );
    }

    #[test]
    fn heal_content_one_bumps_the_reach_narrowed_counter() {
        let pool = crate::test_util::test_pool();
        let ctx = crate::db::AppContext::new("lamad");
        seed_content_row(&pool, &ctx, "rc4-counter", "public");

        let before = crate::metrics::PROJECTION_RECONCILE_REACH_NARROWED
            .with_label_values(&["public", "trusted"])
            .get();
        let head = content_head_wire("rc4-counter", "uhCkk-rc4-counter-head", "trusted");
        project_authenticated_content_head(&head, &pool, &ctx)
            .expect("authenticated projection succeeds");
        let after = crate::metrics::PROJECTION_RECONCILE_REACH_NARROWED
            .with_label_values(&["public", "trusted"])
            .get();

        assert_eq!(
            after - before,
            1,
            "one narrowing patch must bump the {{from=public,to=trusted}} counter by exactly 1"
        );
    }

    #[test]
    fn heal_content_one_does_not_flag_a_safe_to_safe_reach_pair_as_narrowing() {
        let pool = crate::test_util::test_pool();
        let ctx = crate::db::AppContext::new("lamad");
        seed_content_row(&pool, &ctx, "rc4-safe", "community");

        let before = crate::metrics::PROJECTION_RECONCILE_REACH_NARROWED
            .with_label_values(&["community", "public"])
            .get();

        // Both sides distribution-safe: the guard must not fire, and the
        // conductor-verified head still stamps.
        let head = content_head_wire("rc4-safe", "uhCkk-rc4-safe-head", "public");
        let outcome = project_authenticated_content_head(&head, &pool, &ctx)
            .expect("authenticated projection succeeds");
        assert!(
            matches!(outcome, crate::db::content_diesel::StampOutcome::Stamped),
            "the head still stamps on a safe-to-safe pair: {outcome:?}"
        );

        let after = crate::metrics::PROJECTION_RECONCILE_REACH_NARROWED
            .with_label_values(&["community", "public"])
            .get();
        assert_eq!(
            after, before,
            "a safe-to-safe pair must never bump the reach-narrowed counter"
        );

        let mut conn = pool.get().unwrap();
        let row = crate::db::content_diesel::get_content(
            &mut conn,
            &ctx,
            "rc4-safe",
            crate::db::content_diesel::MinTrust::Invisible,
        )
        .unwrap()
        .expect("row exists");
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-rc4-safe-head")
        );
        // NOTE: `apply_content_patch_fields` (db/content_diesel.rs:740-797) does
        // not currently apply `ContentProjectionPatch::reach` on the EXISTING-ROW
        // update path at all — a pre-existing gap distinct from this guard (see
        // the shift report). The row's `reach` therefore stays at its SEEDED
        // value regardless of the guard's verdict; this assertion documents that
        // truth rather than a DB write this guard is not positioned to cause.
        assert_eq!(row.reach, "community");
    }

    /// DECLARED-DIVERGENCE ADMISSION: all four conditions are required. The live
    /// dead-end (edge #1291) was a declared row on a chain-holding pod reaching
    /// NO candidate list, so the election got a candidate from neither side.
    #[test]
    fn declared_divergence_admission_requires_all_four_conditions() {
        // The live shape: non-canonical answer, declared row, peer differs, no
        // election yet ⇒ admit.
        assert!(
            declared_divergence_should_route_to_contest(false, true, true, false),
            "this is the ~3.5k/hr refused-declared class the election never heard from"
        );
        // Each condition, negated in turn, must block admission.
        assert!(
            !declared_divergence_should_route_to_contest(true, true, true, false),
            "a canonical answer is HealCanonical's business, not contest's"
        );
        assert!(
            !declared_divergence_should_route_to_contest(false, false, true, false),
            "an UNDECLARED row keeps its existing routes (gapfill_would_self_elect owns it)"
        );
        assert!(
            !declared_divergence_should_route_to_contest(false, true, false, false),
            "no peer advertising a DIFFERENT head means there is nothing to contest"
        );
        assert!(
            !declared_divergence_should_route_to_contest(false, true, true, true),
            "QUIESCENCE: a row already obeying an election must never be re-admitted"
        );
    }

    /// SPIN-DISCHARGE ADMISSION: all four conditions are required. The live
    /// dead-end (2026-08-14): anchor-divergent UNDECLARED rows on the household
    /// mesh (`known_divergent{content}` = 13/13/13, zero `Healed`) spun through
    /// Refreshed→MissLedger forever because the election received a candidate
    /// from NEITHER side of an undeclared two-way root conflict.
    #[test]
    fn undeclared_divergence_admission_requires_all_four_conditions() {
        // The live SPIN shape: non-canonical answer, undeclared row, actionable
        // divergence evidence, no election ⇒ admit.
        assert!(
            undeclared_divergence_should_route_to_contest(false, false, true, false),
            "the SPIN class the election never heard from"
        );
        assert!(
            !undeclared_divergence_should_route_to_contest(true, false, true, false),
            "a canonical answer means an election exists — the ordinary heal obeys it"
        );
        assert!(
            !undeclared_divergence_should_route_to_contest(false, true, true, false),
            "the DECLARED half belongs to declared_divergence_should_route_to_contest"
        );
        assert!(
            !undeclared_divergence_should_route_to_contest(false, false, false, false),
            "no live divergence evidence, nothing to contest"
        );
        assert!(
            !undeclared_divergence_should_route_to_contest(false, false, true, true),
            "QUIESCENCE: a row already obeying an election must never be re-admitted"
        );
    }

    /// The two contest admissions PARTITION the divergent space on the declared
    /// axis: a row is eligible for at most one of them, so no row can be
    /// double-pushed and no divergent-undeclared or divergent-declared row falls
    /// through both.
    #[test]
    fn the_two_contest_admissions_never_both_fire() {
        for canonical in [false, true] {
            for declared in [false, true] {
                for peer_evidence in [false, true] {
                    for election in [false, true] {
                        let declared_route = declared_divergence_should_route_to_contest(
                            canonical,
                            declared,
                            peer_evidence,
                            election,
                        );
                        let undeclared_route = undeclared_divergence_should_route_to_contest(
                            canonical,
                            declared,
                            peer_evidence,
                            election,
                        );
                        assert!(
                            !(declared_route && undeclared_route),
                            "a row must not be claimed by both contest routes \
                             (canonical={canonical}, declared={declared}, \
                              evidence={peer_evidence}, election={election})"
                        );
                        // And together they cover the whole actionable divergent
                        // space: any non-canonical, evidence-backed, un-settled
                        // row is claimed by exactly one of them.
                        if !canonical && peer_evidence && !election {
                            assert!(
                                declared_route || undeclared_route,
                                "an actionable divergent row fell through both \
                                 contest routes (declared={declared})"
                            );
                        }
                    }
                }
            }
        }
    }

    /// Admission and the gapfill guard PARTITION the divergent space: a row is
    /// eligible for at most one of them, so no row can be double-pushed and no
    /// row in the class falls through both.
    #[test]
    fn admission_and_the_gapfill_guard_never_both_fire() {
        for canonical in [false, true] {
            for peer in [false, true] {
                for declared in [None, Some("uhCkk-local")] {
                    for election in [false, true] {
                        let gapfill = gapfill_would_self_elect(canonical, peer, declared);
                        // Peer "differs" is the meaningful case when a hint exists.
                        let admit = declared_divergence_should_route_to_contest(
                            canonical,
                            declared.is_some(),
                            peer,
                            election,
                        );
                        assert!(
                            !(gapfill && admit),
                            "a row must not be claimed by both routes \
                             (canonical={canonical}, peer={peer}, declared={declared:?}, \
                              election={election})"
                        );
                    }
                }
            }
        }
    }

    /// The two routes are complementary on the DECLARED axis specifically: the
    /// gapfill guard covers undeclared rows, admission covers declared ones. That
    /// split is the whole bug — declared rows had no owner.
    #[test]
    fn the_declared_axis_is_now_covered_by_exactly_one_route() {
        // Undeclared, peer declares, non-canonical ⇒ gapfill guard owns it.
        assert!(gapfill_would_self_elect(false, true, None));
        assert!(!declared_divergence_should_route_to_contest(
            false, false, true, false
        ));
        // Declared, peer differs, non-canonical, no election ⇒ admission owns it.
        assert!(!gapfill_would_self_elect(false, true, Some("uhCkk-local")));
        assert!(declared_divergence_should_route_to_contest(
            false, true, true, false
        ));
    }

    #[test]
    fn gapfill_is_unchanged_without_a_peer_hint() {
        assert!(
            !gapfill_would_self_elect(false, false, None),
            "with no peer advertising a declaration there is no better claim to \
             defer to — GapFill on an undeclared row stays exactly as it was"
        );
    }

    #[test]
    fn gapfill_guard_never_fires_on_a_canonical_answer() {
        // A canonical answer carries real authority; HealCanonical semantics
        // (fill / same-head refresh / provably-forward move) are untouched.
        for peer in [false, true] {
            for local in [None, Some("uhCkk-LOCAL")] {
                assert!(
                    !gapfill_would_self_elect(true, peer, local),
                    "canonical answers keep HealCanonical behavior (peer={peer}, local={local:?})"
                );
            }
        }
    }

    #[test]
    fn gapfill_guard_never_fires_on_an_already_declared_row() {
        // GapFill already refuses to MOVE a declared row (SkippedDeclared), so
        // there is nothing for this guard to protect and deferring would only
        // lose the value-field refresh.
        assert!(!gapfill_would_self_elect(
            false,
            true,
            Some("uhCkk-ALREADY-DECLARED")
        ));
    }

    #[test]
    fn ghost_witness_content_type_guard_is_the_reanchor_guard() {
        // The ghost-witness sweep's content_type skip guard is composed, not
        // forked: it calls the SAME `is_canonical_content_type` the re-anchor
        // path uses (symmetric with `ghost_witness_reuses_the_witness_bounds`
        // for the pacing bounds). Locks the vocabulary at this seam too — the
        // a2o resilience seed steps' 'album' typo must never be treated as
        // re-authorable here either, while its 'narrative' fix must be.
        assert!(!crate::services::reanchor_backfill::is_canonical_content_type("album"));
        assert!(crate::services::reanchor_backfill::is_canonical_content_type("narrative"));
    }

    #[test]
    fn reauthor_failure_classifier_matches_the_two_counted_classes() {
        use crate::error::StorageError;
        // Station A: adam-alpha's re-author call races a busy own-chain
        // writer — "Source chain error: source chain head has moved".
        assert_eq!(
            classify_reauthor_failure_class(&StorageError::Conductor(
                "Zome call failed: Source chain error: source chain head has moved".into()
            )),
            Some("chain_head_moved")
        );
        // Station B: the create collides with content that already has a
        // local entry. Delegates to `reanchor_backfill::is_already_anchored_error`
        // so this sweep and the boot-time re-anchor sweep classify identically.
        assert_eq!(
            classify_reauthor_failure_class(&StorageError::Conductor(
                "Zome call failed: Content with id 'e2e-2f1c' already exists. \
                 Use update_content to modify existing entries"
                    .into()
            )),
            Some("already_exists")
        );
        // A genuine, uncounted failure — still retried next sweep (bumps
        // `failed` in the local tally), just not a labeled Prometheus class.
        assert_eq!(
            classify_reauthor_failure_class(&StorageError::Conductor(
                "Guest(\"not the author\")".into()
            )),
            None
        );
        assert_eq!(
            classify_reauthor_failure_class(&StorageError::Timeout("per-attempt".into())),
            None
        );
    }

    // ── F-B tail reservation: "priority, not exclusion" made structural ──

    /// (a) **Nothing changes while the cap is not binding.** The reservation is
    /// a no-op whenever the eligible class fits inside `cap - reserve`, so every
    /// sweep that was already draining its candidates behaves byte-for-byte as
    /// it did before 2026-08-03. A cure that changed the common case would be a
    /// new risk, not a fix.
    #[test]
    fn a_short_eligible_class_composes_exactly_as_it_did_before_the_reservation() {
        let ids: Vec<usize> = (0..300).collect();
        let cap = 200usize;

        for (eligible_n, deferred_n) in [(0, 0), (0, 50), (10, 5), (100, 40), (149, 60)] {
            let eligible: Vec<&usize> = ids[..eligible_n].iter().collect();
            let deferred: Vec<&usize> = ids[200..200 + deferred_n].iter().collect();

            // The pre-reservation composition, stated independently rather than
            // by calling the function under test (no mirror).
            let before: Vec<&usize> = eligible
                .iter()
                .copied()
                .chain(deferred.iter().copied())
                .take(cap)
                .collect();

            let reserve = (cap / 4).min(deferred_n);
            assert!(
                eligible_n <= cap - reserve,
                "fixture must exercise the non-binding case"
            );

            let (after, deferred_in_slice) =
                compose_adopt_slice(eligible.clone(), deferred.clone(), cap);
            assert_eq!(
                after, before,
                "eligible={eligible_n} deferred={deferred_n}: the reservation must be invisible \
                 while the cap is not binding"
            );
            // With nothing truncated, EVERY deferred candidate is still in the slice.
            assert_eq!(deferred_in_slice, deferred_n.min(cap - eligible_n));
        }
    }

    /// SKIP-POINT 1 (Q7): a candidate the trust gradient accepted with
    /// provenance does not spend an election probe. It is the ONLY thing the
    /// pricing verdict removes from phase 1 — the outer scope rule is
    /// untouched.
    #[test]
    fn an_accepted_candidate_skips_its_election_probe() {
        // head absent (probe-eligible) + accepted -> skipped.
        assert!(!should_batch_probe_election(false, true));
        // head absent + not accepted -> probed, exactly as before Q7.
        assert!(should_batch_probe_election(false, false));
    }

    /// The pricing verdict can only ever NARROW the probe scope, never widen
    /// it: a candidate whose conductor DID answer is out of scope for the obey
    /// arm and stays out regardless of what the pricer said.
    #[test]
    fn pricing_never_widens_the_probe_scope() {
        for accepted in [false, true] {
            assert!(
                !should_batch_probe_election(true, accepted),
                "a head-present candidate must never be probed (accepted={accepted})"
            );
        }
        // And the composed predicate is exactly the old one when nothing is
        // accepted — the behavior-neutral case.
        for head_present in [false, true] {
            assert_eq!(
                should_batch_probe_election(head_present, false),
                crate::services::head_adoption::should_probe_election(head_present),
                "unpriced behavior must be byte-identical (head_present={head_present})"
            );
        }
    }

    /// (b) **The live truncation, cured.** The 2026-08-03 shape was
    /// `candidates: 395, attempted: 200, backoff_deferred: 134` — 261 eligible
    /// in front of 134 deferred, and `.take(200)` dropped all 134. The deferred
    /// class is exactly the conductor-missing one whose `try_obey_visible_election`
    /// probe is its only converging arm, so excluding it for the whole backoff
    /// window inverted the lever's stated promise.
    #[test]
    fn a_binding_cap_still_reserves_a_tail_for_the_deferred_class() {
        let ids: Vec<usize> = (0..1000).collect();
        let cap = 200usize;

        // The live pod's own numbers.
        let eligible: Vec<&usize> = ids[..261].iter().collect();
        let deferred: Vec<&usize> = ids[500..634].iter().collect();
        let reserve = (cap / 4).min(deferred.len());
        assert_eq!(
            reserve, 50,
            "a quarter of the cap, capped by what is deferred"
        );

        let (work, deferred_in_slice) = compose_adopt_slice(eligible, deferred.clone(), cap);

        assert_eq!(
            work.len(),
            cap,
            "the slice is still exactly the per-tick cap"
        );
        assert_eq!(
            deferred_in_slice, reserve,
            "the deferred class must hold the reserved tail, not be truncated off the end"
        );

        // The tail is literally the deferred candidates, in order, at the end.
        let tail: Vec<&usize> = work[cap - reserve..].to_vec();
        let expected_tail: Vec<&usize> = deferred[..reserve].to_vec();
        assert_eq!(tail, expected_tail);

        // …and the eligible class still holds the whole front, in order.
        assert!(work[..cap - reserve].iter().all(|v| **v < 261));

        // The pre-cure composition, stated independently, so this test witnesses
        // the BUG and not merely the new behaviour: 261 eligible ids filled the
        // 200-slot slice outright, and every one of the 134 deferred ids was
        // truncated off the end.
        let before: Vec<&usize> = ids[..261]
            .iter()
            .chain(deferred.iter().copied())
            .take(cap)
            .collect();
        assert_eq!(before.len(), cap);
        assert!(
            !before.iter().any(|v| **v >= 500),
            "pre-cure: not one deferred id survived the truncation — which is the exclusion the \
             F-B lever's doc says never happens"
        );
    }

    /// (c) **An empty deferred class costs the eligible class nothing.** The
    /// reserve is `min`'d against `deferred.len()`, so a pod with no backoff
    /// entries gives the full cap to contestable ids — the reservation is a
    /// floor for the deferred class, never a quota withheld from the eligible
    /// one.
    #[test]
    fn an_empty_deferred_class_gives_the_full_cap_to_eligible_candidates() {
        let ids: Vec<usize> = (0..1000).collect();
        let cap = 200usize;
        let eligible: Vec<&usize> = ids[..500].iter().collect();

        let (work, deferred_in_slice) = compose_adopt_slice(eligible, Vec::new(), cap);

        assert_eq!(work.len(), cap);
        assert_eq!(deferred_in_slice, 0);
        let expected: Vec<&usize> = ids[..cap].iter().collect();
        assert_eq!(
            work, expected,
            "no reservation withheld from the eligible class"
        );
    }

    // ── B2a: trust-gradient adopt-slice ordering (the zero-load lever) ──

    /// (a) **A health-ranked candidate precedes an unproven-prior one.** A
    /// courier with a recorded, above-prior carried share must be pulled ahead
    /// of a candidate whose courier (or lack of one) has never been asked —
    /// even against FIFO order, which is the whole point of the lever.
    #[test]
    fn a_health_ranked_candidate_precedes_an_unproven_prior_candidate() {
        let _guard = crate::services::advertiser_health::test_exclusive();
        crate::services::advertiser_health::reset();
        crate::services::advertiser_health::record("healthy-peer", true);
        crate::services::advertiser_health::record("healthy-peer", true);
        crate::services::advertiser_health::record("healthy-peer", true);
        // "unproven-peer" is never recorded — it stays at the untracked prior.

        let healthy = AdoptCandidate {
            id: "healthy-id".to_string(),
            head: None,
        };
        let unproven = AdoptCandidate {
            id: "unproven-id".to_string(),
            head: None,
        };
        let mut hints = crate::services::head_adoption::PeerHeadHints::new();
        hints.insert(
            healthy.id.clone(),
            crate::services::head_adoption::PeerHeadHint::sole(
                "action-a".to_string(),
                None,
                "healthy-peer".to_string(),
            ),
        );
        hints.insert(
            unproven.id.clone(),
            crate::services::head_adoption::PeerHeadHint::sole(
                "action-b".to_string(),
                None,
                "unproven-peer".to_string(),
            ),
        );

        // FIFO would put `unproven` first; the trust gradient must invert it.
        let eligible = vec![&unproven, &healthy];
        let ordered = order_eligible_by_trust_gradient(eligible, &hints);
        assert_eq!(
            ordered.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec![healthy.id.as_str(), unproven.id.as_str()],
            "the candidate with an actually-carrying courier must lead"
        );
        crate::services::advertiser_health::reset();
    }

    /// (b) **A tie in health breaks on courier plurality.** Two candidates whose
    /// couriers are both entirely untracked score identically at the untracked
    /// prior — the tiebreak must then favour the candidate with MORE alternates
    /// (`alternates.len()`), not fall through to FIFO yet.
    #[test]
    fn a_tie_in_health_breaks_on_courier_plurality() {
        let _guard = crate::services::advertiser_health::test_exclusive();
        crate::services::advertiser_health::reset();

        let few = AdoptCandidate {
            id: "few-couriers".to_string(),
            head: None,
        };
        let many = AdoptCandidate {
            id: "many-couriers".to_string(),
            head: None,
        };
        let mut hints = crate::services::head_adoption::PeerHeadHints::new();
        hints.insert(
            few.id.clone(),
            crate::services::head_adoption::PeerHeadHint::sole(
                "action-a".to_string(),
                None,
                "p1".to_string(),
            ),
        );
        let mut many_hint = crate::services::head_adoption::PeerHeadHint::sole(
            "action-b".to_string(),
            None,
            "p2".to_string(),
        );
        many_hint.alternates = vec!["p3".to_string(), "p4".to_string()];
        hints.insert(many.id.clone(), many_hint);

        // FIFO would put `few` first; untracked couriers tie on health, so
        // courier plurality must decide.
        let eligible = vec![&few, &many];
        let ordered = order_eligible_by_trust_gradient(eligible, &hints);
        assert_eq!(
            ordered.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec![many.id.as_str(), few.id.as_str()],
            "more courier plurality wins a health tie"
        );
        crate::services::advertiser_health::reset();
    }

    /// (c) **Ordering the eligible class never promotes a candidate across
    /// classes.** [`order_eligible_by_trust_gradient`] receives and returns only
    /// the eligible `Vec` — it must be a pure permutation of that same set, and
    /// a deferred id must never appear in its output.
    #[test]
    fn ordering_the_eligible_class_never_promotes_a_candidate_across_classes() {
        let _guard = crate::services::advertiser_health::test_exclusive();
        crate::services::advertiser_health::reset();

        let all: Vec<AdoptCandidate> = (0..10)
            .map(|i| AdoptCandidate {
                id: format!("id-{i}"),
                head: None,
            })
            .collect();
        let eligible: Vec<&AdoptCandidate> = all[..6].iter().collect();
        let deferred_ids: std::collections::HashSet<&str> =
            all[6..].iter().map(|c| c.id.as_str()).collect();
        let hints = crate::services::head_adoption::PeerHeadHints::new();

        let ordered = order_eligible_by_trust_gradient(eligible.clone(), &hints);

        let ordered_ids: std::collections::HashSet<&str> =
            ordered.iter().map(|c| c.id.as_str()).collect();
        let eligible_ids: std::collections::HashSet<&str> =
            eligible.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ordered_ids, eligible_ids,
            "reordering must be a permutation of the SAME set — nothing added, nothing dropped"
        );
        assert!(
            ordered_ids.is_disjoint(&deferred_ids),
            "ordering the eligible class must never introduce a deferred id"
        );
        crate::services::advertiser_health::reset();
    }

    /// The reservation must never widen the bounded-work budget it rides inside:
    /// the slice is capped, the reserve is a fraction of that same cap, and the
    /// 120s wall clock stays authoritative over both (C6a).
    #[test]
    fn the_tail_reservation_never_widens_the_bounded_work_budget() {
        let ids: Vec<usize> = (0..2000).collect();
        let cap = WITNESS_MAX_PER_TICK as usize;

        for (eligible_n, deferred_n) in [(0, 0), (1, 1), (500, 500), (1, 900), (900, 1)] {
            let eligible: Vec<&usize> = ids[..eligible_n].iter().collect();
            let deferred: Vec<&usize> = ids[1000..1000 + deferred_n].iter().collect();
            let (work, deferred_in_slice) = compose_adopt_slice(eligible, deferred, cap);

            assert!(
                work.len() <= cap,
                "eligible={eligible_n} deferred={deferred_n} produced {} > cap {cap}",
                work.len()
            );
            assert_eq!(work.len(), (eligible_n + deferred_n).min(cap));
            assert!(deferred_in_slice <= work.len());
            // The reserved share is a FLOOR for the deferred class, never a
            // ceiling on it: when the eligible class alone could fill the slice,
            // the deferred class takes exactly the reserve and no more, so three
            // quarters of the sweep stays on ids that can actually mint. When
            // eligible is short, deferred still takes the whole remainder.
            if eligible_n >= cap {
                assert_eq!(
                    deferred_in_slice,
                    (cap / 4).min(deferred_n),
                    "eligible={eligible_n} deferred={deferred_n}: a saturating eligible class \
                     must yield exactly the reserve"
                );
            }
        }
        // The wall-clock budget's own bound is asserted by
        // `ghost_witness_reuses_the_witness_bounds`; it is unchanged by this
        // function, which is the point — the reservation re-orders a fixed
        // slice and touches neither the cap nor the clock.
    }

    #[test]
    fn ghost_witness_reuses_the_witness_bounds() {
        // The ghost sweep runs on the SAME heal leg as `witness_bootstrap`, so it
        // must not introduce a second, unbounded conductor load: it reuses the
        // per-tick cap and the wall-clock budget, both now read off ONE
        // `HealPacing` rather than two free-standing consts. Locking this keeps a
        // future tuning change from bounding one sweep and not the other.
        //
        // The third bound this test used to assert — a per-item sleep — was
        // DELETED by L1: 25ms in front of a 0.4–1s conductor write is not
        // backpressure protection, it is a constant standing in for one. The two
        // bounds that remain are real, and the closed-loop
        // `AdaptiveBatchBudget` is what now reacts to actual conductor pressure.
        let pacing = HealPacing::default();
        assert!(pacing.witness_max_per_tick > 0);
        assert!(!pacing.witness_sweep_budget.is_zero());
        assert_eq!(
            pacing.witness_max_per_tick, WITNESS_MAX_PER_TICK,
            "the fold into HealPacing must not silently change the cap"
        );
        assert_eq!(pacing.witness_sweep_budget, WITNESS_SWEEP_BUDGET);
    }

    /// STRICT ORDERING INVARIANT: the caller-side per-attempt timeout must stay
    /// strictly ABOVE the in-wasm extern budget, on EVERY pacing profile.
    ///
    /// Why it is a safety property and not a tuning preference:
    /// `HcClient::call_zome` has no cancellation, so if the caller's timeout
    /// fired FIRST the conductor would keep executing the batch with nobody
    /// listening — and the partial results the extern's own deadline exists to
    /// return would be thrown away. The whole in-wasm-deadline design is
    /// pointless unless the outer bound is looser than the inner one.
    #[test]
    fn the_attempt_timeout_stays_above_the_extern_budget() {
        for (name, pacing) in [
            ("default", HealPacing::default()),
            ("test_fast", HealPacing::test_fast()),
        ] {
            assert!(
                pacing.attempt_timeout > pacing.batch_extern_budget,
                "{name}: attempt_timeout {:?} must be STRICTLY above the extern budget {:?} — \
                 an outer timeout that fires first abandons a still-executing conductor call \
                 and discards the partial results the in-wasm deadline exists to deliver",
                pacing.attempt_timeout,
                pacing.batch_extern_budget,
            );
            assert!(
                !pacing.batch_extern_budget.is_zero(),
                "{name}: a zero extern budget would make every batch return everything \
                 unattempted"
            );
        }
    }

    /// The saturated-conductor band, as a test (2026-08-16, matthew 0/hr):
    /// `get_links` → `cascading()` blocks on a semaphore-gated read permit with
    /// a 10s `ACQUIRE_TIMEOUT_MS` (documented at the coordinator's
    /// `batch_deadline_admission`), so on a saturated conductor ONE id can cost
    /// ~10s. A 4s extern budget therefore admitted id #0, blew the whole budget
    /// on it, and refused ids #1..N — every call `budget_exhausted`, healed
    /// 0/hr, forever. Three bounds make the batch plane survive that regime:
    ///
    /// 1. budget > 10s — a second id is admitted even when the first ate a full
    ///    permit-acquire timeout, so a batch is never structurally reduced to a
    ///    single-id call;
    /// 2. budget ≤ the coordinator's 15s `BATCH_BUDGET_CEILING_MS` — asking for
    ///    more is silently clamped, which would make this constant a lie;
    /// 3. attempt_timeout > budget + 10s — the coordinator's admission overshoot
    ///    is bounded by exactly one in-flight id (per-id `sys_time()` checks),
    ///    so the caller-side timeout must outlast budget + one worst-case id or
    ///    it fires on a legitimately-working extern and manufactures a synthetic
    ///    failure out of a call that was about to return partial results.
    #[test]
    fn the_extern_budget_outlasts_a_saturated_read_permit_acquire() {
        // The conductor's `ACQUIRE_TIMEOUT_MS` on the cascading read-permit
        // semaphore — the worst-case cost of ONE id on a saturated conductor.
        let read_permit_acquire = Duration::from_secs(10);
        // The coordinator's `BATCH_BUDGET_CEILING_MS` clamp.
        let coordinator_ceiling = Duration::from_millis(15_000);

        let pacing = HealPacing::default();
        assert!(
            pacing.batch_extern_budget > read_permit_acquire,
            "extern budget {:?} must outlast one saturated permit-acquire ({:?}) \
             or a saturated conductor degenerates every batch to one attempted id",
            pacing.batch_extern_budget,
            read_permit_acquire,
        );
        assert!(
            pacing.batch_extern_budget <= coordinator_ceiling,
            "extern budget {:?} above the coordinator ceiling {:?} is silently \
             clamped — the constant would lie about the deadline actually enforced",
            pacing.batch_extern_budget,
            coordinator_ceiling,
        );
        assert!(
            pacing.attempt_timeout > pacing.batch_extern_budget + read_permit_acquire,
            "attempt_timeout {:?} must exceed extern budget {:?} + one in-flight \
             id's worst-case overshoot ({:?}) — otherwise the caller-side timeout \
             fires on a legitimately-working extern and discards its partial results",
            pacing.attempt_timeout,
            pacing.batch_extern_budget,
            read_permit_acquire,
        );
    }

    /// The concurrency half of the write-guard constraint, as a test: the batch
    /// fan-out must be BELOW the single-id fan-out it replaces. Each batch call
    /// now carries many ids, so holding the old concurrency would multiply the
    /// conductor's load by the batch size — the forbidden move.
    #[test]
    fn the_batch_fanout_is_lower_than_the_single_id_fanout_it_replaces() {
        // The single-id heal leg's HISTORICAL default fan-out, which the batch
        // arms replaced (R1, 2026-08-09): the runtime knob was removed as dead
        // config (plumbed but never read by `heal_content`), but the constant
        // remains as the fixed baseline this test compares against.
        let single_id_fanout = crate::config::DEFAULT_HEAL_RESOLVE_FANOUT;
        for (name, pacing) in [
            ("default", HealPacing::default()),
            ("test_fast", HealPacing::test_fast()),
        ] {
            assert!(
                pacing.head_batch_fanout < single_id_fanout,
                "{name}: batch fan-out {} must be BELOW the single-id fan-out {single_id_fanout} \
                 — each batch call now carries many ids, so holding the old concurrency would \
                 multiply the conductor's load by the batch size (the forbidden move)",
                pacing.head_batch_fanout,
            );
            assert!(
                pacing.head_batch_fanout >= 1,
                "{name}: a zero fan-out would silently turn the arm into a no-op"
            );
        }
    }

    #[test]
    fn witness_per_tick_cap_is_bounded_for_pacing() {
        // (d) per-tick cap: bounded so a large un-witnessed corpus (live alpha
        // shows thousands of rows) greens over many ticks instead of storming a
        // saturated conductor in one sweep.
        const {
            assert!(WITNESS_MAX_PER_TICK > 0, "must author some per tick");
            assert!(
                WITNESS_MAX_PER_TICK <= 500,
                "must stay small enough to pace a multi-thousand-row corpus across ticks"
            );
        }
    }

    #[test]
    fn witness_sweep_budget_is_a_real_bound() {
        // With the per-item sleep deleted there is no longer a "paced floor" to
        // exceed; what still must hold is that the budget is a REAL bound —
        // large enough that a healthy sweep never trips it (so it fires only on
        // a hung/saturated conductor, releasing the single-flight guard) and
        // small enough not to be effectively infinite (which would let one
        // sweep hold the guard for the rest of the process).
        assert!(WITNESS_SWEEP_BUDGET >= Duration::from_secs(30));
        assert!(WITNESS_SWEEP_BUDGET <= Duration::from_secs(600));
    }

    #[test]
    fn witness_guard_is_the_reanchor_once_per_id_classifier() {
        // The witness step's once-per-id guard IS `reanchor_backfill::decide_outcome`
        // (composed, not forked). Assert the three cases the task calls out, so the
        // guarantee is legible at the composition site.
        use crate::error::StorageError;
        use crate::services::reanchor_backfill::{
            decide_outcome, is_already_anchored_error, RowOutcome,
        };

        // (a) A candidate whose head the conductor already holds: create_content is
        // refused ("already exists") and the existing anchor is recovered+stamped →
        // AlreadyAnchored (stamped, NOT a second authored head).
        let already: Result<(), StorageError> = Err(StorageError::Conductor(
            "Zome call failed: Guest(\"Content with id 'seed-1' already exists. \
             Use update_content to modify existing entries.\")"
                .to_string(),
        ));
        assert!(is_already_anchored_error(already.as_ref().unwrap_err()));
        assert_eq!(
            decide_outcome(&already, Some(&Ok(true))),
            RowOutcome::AlreadyAnchored
        );

        // (b) Definitive not-found → authored exactly once (Reanchored). On the
        // NEXT tick the conductor holds it, so create is refused → AlreadyAnchored
        // (authored zero the second time — idempotent).
        let authored: Result<(), StorageError> = Ok(());
        assert_eq!(decide_outcome(&authored, None), RowOutcome::Reanchored);
        assert_eq!(
            decide_outcome(&already, Some(&Ok(true))),
            RowOutcome::AlreadyAnchored
        );

        // (c) Transient/bridge error → Failed (skipped, retried next tick; never a
        // fabricated or duplicate head).
        let transient: Result<(), StorageError> =
            Err(StorageError::Conductor("read plane down".into()));
        assert!(!is_already_anchored_error(transient.as_ref().unwrap_err()));
        assert_eq!(decide_outcome(&transient, None), RowOutcome::Failed);
    }

    /// REGRESSION (alpha freeze, 2026-08-19): an anchored row held at a SCOPED
    /// reach must never classify as an un-anchored gap.
    ///
    /// The classifier answered "is it anchored?" against the distribution-safe
    /// FILTERED map, so a row that is present and anchored but scoped
    /// (`private`/`trusted`/`familiar`/…) satisfied `present` and missed
    /// `local_anchors` — reading as `AnchorGap`. Heal stamps anchors and never
    /// widens reach, and `local_total` counts distribution-safe rows only, so
    /// the row could leave the gap set by NEITHER route: a permanent,
    /// self-renewing gap population re-enqueued every sweep.
    ///
    /// Live shape this pins: matthew `gaps{content}=2585` against
    /// `reanchorPending=1` (one genuinely NULL-anchor row), `local_total` frozen
    /// at 2466 for 7 days, `healed{content}=0` fleet-wide over 24h, and a
    /// `divergent_actionable` floor that made the fleet-quiesce gate
    /// unmeasurable.
    #[test]
    fn an_anchored_row_at_scoped_reach_is_not_an_anchor_gap() {
        use std::collections::{HashMap, HashSet};

        // `s` is present AND anchored, but its reach is outside
        // DISTRIBUTION_SAFE_REACH — so it is absent from the advertised
        // (distribution-safe) map while a peer advertises the same id.
        let present: HashSet<String> = ["s"].iter().map(|x| x.to_string()).collect();
        let anchored_any_reach: HashSet<String> = ["s"].iter().map(|x| x.to_string()).collect();
        let local_anchors: HashMap<String, String> = HashMap::new();

        assert_eq!(
            classify_content_gap(
                "s",
                &present,
                &anchored_any_reach,
                &local_anchors,
                Some("anchor-P")
            ),
            ContentGap::ReachScoped,
            "an anchored row held at a scoped reach is a reach fact, not an anchor gap — \
             enqueueing it for heal creates a population that can never converge"
        );

        // And the genuine un-anchored case must still be an anchor gap: the fix
        // must not silence scenario 2 (the bulk-seeded row that never saw its
        // ContentCommitted).
        let present2: HashSet<String> = ["u"].iter().map(|x| x.to_string()).collect();
        let none_anchored: HashSet<String> = HashSet::new();
        assert_eq!(
            classify_content_gap(
                "u",
                &present2,
                &none_anchored,
                &local_anchors,
                Some("anchor-P")
            ),
            ContentGap::AnchorGap,
            "a row with no DHT anchor at all is still the healable anchor-gap class"
        );
    }

    #[test]
    fn content_gap_classification_absent_null_divergent() {
        use std::collections::{HashMap, HashSet};

        // present: b (un-anchored), c (anchored=X), d (anchored=X). a is absent.
        let present: HashSet<String> = ["b", "c", "d"].iter().map(|s| s.to_string()).collect();
        // reach-agnostic anchored set: c and d are anchored; b is not.
        let anchored_any_reach: HashSet<String> =
            ["c", "d"].iter().map(|s| s.to_string()).collect();
        // local anchored set (list_content_anchor_inventory): only c and d.
        let mut local_anchors: HashMap<String, String> = HashMap::new();
        local_anchors.insert("c".into(), "anchor-X".into());
        local_anchors.insert("d".into(), "anchor-X".into());

        // (a) advertised but absent locally → SKIP.
        assert_eq!(
            classify_content_gap(
                "a",
                &present,
                &anchored_any_reach,
                &local_anchors,
                Some("anchor-Z")
            ),
            ContentGap::AbsentLocal
        );
        // (b) present but un-anchored (not in local_anchors) → anchor-gap.
        assert_eq!(
            classify_content_gap(
                "b",
                &present,
                &anchored_any_reach,
                &local_anchors,
                Some("anchor-Y")
            ),
            ContentGap::AnchorGap
        );
        // (c) present + anchored, peer anchor disagrees → divergent.
        assert_eq!(
            classify_content_gap(
                "c",
                &present,
                &anchored_any_reach,
                &local_anchors,
                Some("anchor-Y")
            ),
            ContentGap::Divergent
        );
        // (d) present + anchored, peer anchor agrees → in sync.
        assert_eq!(
            classify_content_gap(
                "d",
                &present,
                &anchored_any_reach,
                &local_anchors,
                Some("anchor-X")
            ),
            ContentGap::InSync
        );
        // (c) present + anchored, peer advertised EMPTY anchor → NOT divergence
        // (an un-anchored peer is not evidence our anchor is wrong).
        assert_eq!(
            classify_content_gap("c", &present, &anchored_any_reach, &local_anchors, Some("")),
            ContentGap::InSync
        );
        // (c) present + anchored, peer advertised NO anchor → in sync.
        assert_eq!(
            classify_content_gap("c", &present, &anchored_any_reach, &local_anchors, None),
            ContentGap::InSync
        );
    }

    // ── Heal-leg pacing: the saturated-conductor cure (retry + budget) ──

    #[test]
    fn transient_classifier_splits_timeout_from_logic() {
        use crate::error::StorageError;
        // The exact verbatim conductor text adam's Loki shows is transient.
        assert!(is_transient_conductor_error(&StorageError::Conductor(
            "Zome call failed: Websocket error: Timeout".into()
        )));
        assert!(is_transient_conductor_error(&StorageError::Timeout(
            "per-attempt".into()
        )));
        assert!(is_transient_conductor_error(&StorageError::Connection(
            "read timed out".into()
        )));
        // A logic/decode error is NOT transient — no free window fixes it, so no
        // in-leg retry (it would just burn budget).
        assert!(!is_transient_conductor_error(&StorageError::Conductor(
            "Guest(\"not the author\")".into()
        )));
        assert!(!is_transient_conductor_error(&StorageError::Validation(
            "bad enum".into()
        )));
    }

    #[test]
    fn heal_pacing_prioritizes_rea_and_bounds_attempts() {
        let p = HealPacing::default();
        assert!(
            p.max_row_retries >= 1,
            "a transient row must get at least one in-leg retry"
        );
        assert!(
            p.attempt_timeout < Duration::from_secs(60),
            "per-attempt timeout must be tighter than the conductor's ~60s WS timeout"
        );
        assert!(
            p.rea_leg_budget <= p.content_leg_budget,
            "rea's reserved budget must not exceed content's (rea is prioritized, small backlog)"
        );
        assert!(p.rea_leg_budget > Duration::ZERO && p.content_leg_budget > Duration::ZERO);
        // Jittered backoff stays within [min, min+span).
        let b = p.backoff();
        assert!(b >= p.backoff_min && b < p.backoff_min + p.backoff_span);
    }

    #[test]
    fn heal_outcome_labels_are_stable() {
        // The `/metrics` label vocabulary is a wire contract — pin it.
        assert_eq!(HealOutcomeKind::Healed.label(), "healed");
        assert_eq!(HealOutcomeKind::TimeoutRetried.label(), "timeout_retried");
        assert_eq!(
            HealOutcomeKind::TimeoutExhausted.label(),
            "timeout_exhausted"
        );
        assert_eq!(HealOutcomeKind::Missing.label(), "missing");
        assert_eq!(HealOutcomeKind::Failed.label(), "failed");
    }

    #[tokio::test]
    async fn call_with_retry_recovers_after_one_transient() {
        use crate::error::StorageError;
        let pacing = HealPacing::test_fast();
        let calls = std::cell::Cell::new(0u32);
        let r = call_with_retry(&pacing, || {
            let n = calls.get();
            calls.set(n + 1);
            async move {
                if n == 0 {
                    // First attempt: a WS timeout (the adam signature).
                    Err::<i32, StorageError>(StorageError::Conductor(
                        "Websocket error: Timeout".into(),
                    ))
                } else {
                    Ok(7)
                }
            }
        })
        .await;
        assert_eq!(r.result.expect("recovered"), 7);
        assert!(r.retried, "success came after a transient retry");
        assert_eq!(calls.get(), 2, "one retry after the first transient");
    }

    #[tokio::test]
    async fn call_with_retry_exhausts_on_persistent_transient() {
        use crate::error::StorageError;
        let pacing = HealPacing::test_fast(); // max_row_retries = 2 → 3 attempts
        let calls = std::cell::Cell::new(0u32);
        let r = call_with_retry(&pacing, || {
            calls.set(calls.get() + 1);
            async { Err::<i32, StorageError>(StorageError::Timeout("wedged".into())) }
        })
        .await;
        assert!(
            r.result.is_err(),
            "a persistently-wedged row stays a failure"
        );
        assert!(r.retried);
        assert_eq!(calls.get(), 3, "1 initial + max_row_retries(2) attempts");
    }

    #[tokio::test]
    async fn call_with_retry_no_retry_on_non_transient() {
        use crate::error::StorageError;
        let pacing = HealPacing::test_fast();
        let calls = std::cell::Cell::new(0u32);
        let r = call_with_retry(&pacing, || {
            calls.set(calls.get() + 1);
            async { Err::<i32, StorageError>(StorageError::Validation("bad".into())) }
        })
        .await;
        assert!(r.result.is_err());
        assert!(!r.retried, "a non-transient error is never retried in-leg");
        assert_eq!(calls.get(), 1, "exactly one attempt for a logic error");
    }

    // ---- Cure 3: retry classification (synthetic vs answered timeout) --------
    //
    // The distinction exists because `HcClient::call_zome` has no cancellation:
    // when OUR `tokio::time::timeout` fires we stop awaiting, but the conductor
    // keeps executing the call. Retrying therefore stacks concurrent zome calls
    // on an already-unresponsive conductor instead of re-trying anything.

    #[test]
    fn synthetic_attempt_timeout_is_distinguished_from_an_answered_one() {
        use crate::error::StorageError;
        // The exact shape `call_with_retry` manufactures on an elapsed deadline.
        let synthetic = StorageError::Timeout(format!(
            "{HEAL_SYNTHETIC_TIMEOUT_MARKER} {:?}",
            Duration::from_secs(15)
        ));
        assert!(is_synthetic_attempt_timeout(&synthetic));
        assert!(
            is_transient_conductor_error(&synthetic),
            "still transient — the metric label must not change"
        );
        assert!(
            !should_retry_attempt(&synthetic),
            "our own uncancelled-call timeout must NOT be retried"
        );

        // A timeout the conductor actually answered with stays retryable.
        let answered = StorageError::Conductor("Websocket error: Timeout".into());
        assert!(!is_synthetic_attempt_timeout(&answered));
        assert!(should_retry_attempt(&answered));

        // A bare Timeout that is not ours (e.g. another layer) is still retried.
        let other_timeout = StorageError::Timeout("wedged".into());
        assert!(!is_synthetic_attempt_timeout(&other_timeout));
        assert!(should_retry_attempt(&other_timeout));

        // A logic error is neither.
        let logic = StorageError::Validation("bad".into());
        assert!(!is_synthetic_attempt_timeout(&logic));
        assert!(!should_retry_attempt(&logic));
    }

    #[tokio::test]
    async fn call_with_retry_attempts_a_hung_call_exactly_once() {
        use crate::error::StorageError;
        // A conductor that never answers: the per-attempt deadline elapses.
        let pacing = HealPacing {
            attempt_timeout: Duration::from_millis(20),
            ..HealPacing::test_fast()
        };
        let calls = std::cell::Cell::new(0u32);
        let r = call_with_retry(&pacing, || {
            calls.set(calls.get() + 1);
            async {
                // Never resolves within the deadline.
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok::<i32, StorageError>(1)
            }
        })
        .await;

        let err = r.result.expect_err("a hung call fails");
        assert!(
            is_synthetic_attempt_timeout(&err),
            "the failure is our synthetic deadline, got: {err}"
        );
        assert_eq!(
            calls.get(),
            1,
            "a hung (uncancellable) call is attempted ONCE — retrying it would \
             stack concurrent zome calls on an unresponsive conductor"
        );
        assert!(!r.retried, "no retry was taken, so none is reported");
    }

    // ---- Cure 3: the unresponsive-conductor leg circuit ----------------------

    /// Build the synthetic error the circuit counts.
    fn synthetic_timeout_err() -> crate::error::StorageError {
        crate::error::StorageError::Timeout(format!(
            "{HEAL_SYNTHETIC_TIMEOUT_MARKER} {:?}",
            Duration::from_secs(15)
        ))
    }

    #[test]
    fn heal_circuit_opens_on_consecutive_synthetic_timeouts() {
        let mut c = HealCircuit::new(3);
        for i in 1..3 {
            c.record::<i32>(&Err(synthetic_timeout_err()));
            assert!(!c.is_open(), "must not open before the threshold (i={i})");
        }
        c.record::<i32>(&Err(synthetic_timeout_err()));
        assert!(c.is_open(), "opens at the threshold");
        assert_eq!(c.consecutive_timeouts(), 3);
    }

    #[test]
    fn heal_circuit_closes_on_first_success() {
        let mut c = HealCircuit::new(2);
        c.record::<i32>(&Err(synthetic_timeout_err()));
        c.record::<i32>(&Err(synthetic_timeout_err()));
        assert!(c.is_open());
        c.record(&Ok(1));
        assert!(!c.is_open(), "a success closes the circuit outright");
        assert_eq!(c.consecutive_timeouts(), 0);
    }

    #[test]
    fn heal_circuit_answered_failure_breaks_the_streak() {
        use crate::error::StorageError;
        let mut c = HealCircuit::new(3);
        c.record::<i32>(&Err(synthetic_timeout_err()));
        c.record::<i32>(&Err(synthetic_timeout_err()));
        // The conductor ANSWERED — with an error, but it is responsive. The
        // circuit tracks unresponsiveness, not row-level failure.
        c.record::<i32>(&Err(StorageError::Validation("bad".into())));
        assert_eq!(c.consecutive_timeouts(), 0, "streak broken by an answer");
        c.record::<i32>(&Err(synthetic_timeout_err()));
        assert!(!c.is_open(), "the streak restarted, so 1 < threshold 3");
    }

    #[test]
    fn heal_circuit_threshold_zero_never_opens() {
        let mut c = HealCircuit::new(0);
        for _ in 0..50 {
            c.record::<i32>(&Err(synthetic_timeout_err()));
        }
        assert!(!c.is_open(), "threshold 0 disables the circuit");
    }

    // ---- Cure 2: timeout → peer-adoption routing ----------------------------

    #[test]
    fn timeout_routes_to_adopt_only_with_a_peer_hint() {
        // The hole this closes: a transient failure WITH a peer declaration used
        // to land in neither candidate list and was silently dropped every sweep.
        assert!(
            timeout_should_route_to_adopt(true, true),
            "transient + a peer advertising a declaration ⇒ hand to the adopt arm"
        );
        assert!(
            !timeout_should_route_to_adopt(true, false),
            "no peer hint ⇒ nothing to adopt FROM"
        );
        assert!(
            !timeout_should_route_to_adopt(false, true),
            "a decode/logic error is not something adoption can fix"
        );
        assert!(!timeout_should_route_to_adopt(false, false));
    }

    // ---- 2026-08-15: the three-class conductor-error taxonomy ---------------
    //
    // susan (2026-07-31) failed ~64.6k rows in 12h against ~5k that reached the
    // `Ok(None)` branch: her storage→own-conductor websocket was gone, and every
    // one of those failures classified as non-transient (no retry, no adopt) AND
    // reset `HealCircuit`'s streak, so she walked her whole pending set every
    // sweep at 3ms/row with zero yield. matthew (2026-08-15) added the second
    // misroute: `deadline has elapsed` — the conductor ANSWERING with its own
    // blown budget — matched nothing and was treated like a decode error.

    /// The verbatim susan Loki text, the shape this taxonomy exists for.
    fn ws_closed_err() -> crate::error::StorageError {
        crate::error::StorageError::Conductor(
            "Zome call failed: Websocket error: Websocket closed: No connection".into(),
        )
    }

    /// The shape an admission shed takes (`conductor_admission::shed_error`).
    fn admission_shed_err() -> crate::error::StorageError {
        crate::error::StorageError::Timeout(format!(
            "{}: no conductor permit for content_store within 1000ms \
             (class=background, capacity=8, in_flight=8) — nothing was dispatched",
            crate::conductor_admission::ADMISSION_SHED_MARKER
        ))
    }

    #[test]
    fn never_answered_texts_are_transient_but_never_retried() {
        use crate::error::StorageError;
        for err in [
            ws_closed_err(),
            StorageError::Conductor("Zome call failed: Connection refused (os error 111)".into()),
            StorageError::HolochainClient("connection reset by peer".into()),
            StorageError::Connection("Connection closed".into()),
            synthetic_timeout_err(),
        ] {
            assert_eq!(
                classify_conductor_error(&err),
                ConductorErrorClass::NeverAnswered,
                "the conductor never had a chance to answer: {err}"
            );
            assert!(
                is_transient_conductor_error(&err),
                "a dead socket is our conductor's condition, not a verdict about \
                 the row — it must reach the adopt route: {err}"
            );
            assert!(is_never_answered(&err), "{err}");
            assert!(
                !should_retry_attempt(&err),
                "an in-leg re-dial only spends the backoff proving the socket is \
                 still gone (and for the synthetic shape, stacks load): {err}"
            );
        }
    }

    #[test]
    fn deadline_elapsed_is_an_answered_busy_signal() {
        use crate::error::StorageError;
        // Both live shapes, matthew 2026-08-15: the zome-call text and the
        // `host_fn/get.rs` wasm-host text (which the batch resolver surfaces
        // through `StorageError::Internal`).
        for err in [
            StorageError::Conductor(
                "Zome call failed: Source chain error: deadline has elapsed".into(),
            ),
            StorageError::Internal("WasmError { error: Host(\"deadline has elapsed\") }".into()),
        ] {
            assert_eq!(
                classify_conductor_error(&err),
                ConductorErrorClass::DeadlineElapsed,
                "{err}"
            );
            assert!(
                is_transient_conductor_error(&err),
                "the conductor's own blown budget is a busy signal, not a decode \
                 error: {err}"
            );
            assert!(
                should_retry_attempt(&err),
                "it ANSWERED, so a retry genuinely re-tries: {err}"
            );
            assert!(
                !is_never_answered(&err),
                "it ANSWERED — the unresponsiveness streak must not count it: {err}"
            );
        }
    }

    #[test]
    fn admission_shed_stays_backpressure_shaped() {
        // TRIPWIRE (bccdc643b): a shed is LOCAL capacity pressure and says
        // nothing about the conductor. It must not slide into the
        // never-answered class, where it could open the circuit and shed a leg
        // a perfectly responsive conductor was serving.
        let shed = admission_shed_err();
        assert!(crate::conductor_admission::is_admission_shed(&shed));
        assert_eq!(
            classify_conductor_error(&shed),
            ConductorErrorClass::AdmissionShed
        );
        assert!(!is_never_answered(&shed), "a shed must not feed the streak");
        assert!(
            is_transient_conductor_error(&shed),
            "unchanged: backpressure"
        );
        assert!(
            should_retry_attempt(&shed),
            "unchanged: the next attempt may find a permit"
        );
    }

    #[test]
    fn logic_errors_stay_outside_every_transient_class() {
        use crate::error::StorageError;
        for err in [
            StorageError::Validation("bad enum".into()),
            StorageError::Conductor("Guest(\"not the author\")".into()),
        ] {
            assert_eq!(classify_conductor_error(&err), ConductorErrorClass::Other);
            assert!(!is_transient_conductor_error(&err), "{err}");
            assert!(!should_retry_attempt(&err), "{err}");
            assert!(!is_never_answered(&err), "{err}");
        }
    }

    #[test]
    fn adopt_routing_covers_every_transient_class() {
        use crate::error::StorageError;
        // The gate takes the `is_transient_conductor_error` bit, so this is the
        // table-test for "which error texts can be rescued by a peer".
        let routed = |err: &StorageError, hint: bool| {
            timeout_should_route_to_adopt(is_transient_conductor_error(err), hint)
        };

        let answered_timeout =
            StorageError::Conductor("Zome call failed: Websocket error: Timeout".into());
        let deadline = StorageError::Conductor(
            "Zome call failed: Source chain error: deadline has elapsed".into(),
        );
        let ws_closed = ws_closed_err();

        for (label, err) in [
            ("answered timeout", &answered_timeout),
            ("deadline has elapsed", &deadline),
            ("websocket closed / no connection", &ws_closed),
        ] {
            assert!(
                routed(err, true),
                "{label}: our conductor's own condition + a peer advertising a \
                 declaration ⇒ hand to the adopt arm"
            );
            assert!(
                !routed(err, false),
                "{label}: no peer hint ⇒ nothing to adopt FROM"
            );
        }

        // Unchanged: adoption cannot fix a decode/logic verdict.
        assert!(!routed(&StorageError::Validation("bad enum".into()), true));
    }

    #[test]
    fn heal_circuit_trips_on_a_dead_socket_streak() {
        // The susan case: twelve instant `Websocket closed` failures in 3ms used
        // to RESET the streak (read as "the conductor answered"), so the circuit
        // never opened and the leg never yielded.
        let mut c = HealCircuit::new(3);
        for i in 1..3 {
            c.record::<i32>(&Err(ws_closed_err()));
            assert!(!c.is_open(), "must not open before the threshold (i={i})");
        }
        c.record::<i32>(&Err(ws_closed_err()));
        assert!(c.is_open(), "a dead-socket streak opens the circuit");
        assert_eq!(c.consecutive_timeouts(), 3);
    }

    #[test]
    fn heal_circuit_streak_mixes_both_never_answered_shapes() {
        // One streak, not two: a hung call and a dead socket are the same
        // evidence — the conductor never had a chance to answer.
        let mut c = HealCircuit::new(3);
        c.record::<i32>(&Err(synthetic_timeout_err()));
        c.record::<i32>(&Err(ws_closed_err()));
        assert!(!c.is_open());
        c.record::<i32>(&Err(synthetic_timeout_err()));
        assert!(c.is_open(), "the two shapes share one streak");
        assert_eq!(c.consecutive_timeouts(), 3);
    }

    #[test]
    fn heal_circuit_answered_busy_signals_break_the_streak() {
        use crate::error::StorageError;
        let mut c = HealCircuit::new(3);
        c.record::<i32>(&Err(ws_closed_err()));
        c.record::<i32>(&Err(synthetic_timeout_err()));
        // `deadline has elapsed` came FROM the conductor: it is responsive
        // (busy, but responsive), so the unresponsiveness streak breaks.
        c.record::<i32>(&Err(StorageError::Conductor(
            "Zome call failed: Source chain error: deadline has elapsed".into(),
        )));
        assert_eq!(
            c.consecutive_timeouts(),
            0,
            "an ANSWER — even a busy one — breaks the streak"
        );
        assert!(!c.is_open());
        // So does an admission shed (local pressure, not conductor evidence).
        c.record::<i32>(&Err(ws_closed_err()));
        c.record::<i32>(&Err(admission_shed_err()));
        assert_eq!(
            c.consecutive_timeouts(),
            0,
            "a shed must not feed the streak"
        );
        // And the streak still restarts cleanly afterwards.
        for _ in 0..3 {
            c.record::<i32>(&Err(ws_closed_err()));
        }
        assert!(
            c.is_open(),
            "the streak restarted and reached the threshold"
        );
    }

    // =========================================================================
    // DRAIN LEVERS (2026-08-07) — the heal leg's throughput seam
    // =========================================================================

    /// A resolver that records how many of itself are in flight at once, so the
    /// concurrency bound can be asserted as a FACT about the running pipeline
    /// rather than inferred from the `buffered` argument.
    #[derive(Default)]
    struct ConcurrencyProbe {
        in_flight: std::sync::atomic::AtomicUsize,
        peak: std::sync::atomic::AtomicUsize,
    }

    impl ConcurrencyProbe {
        async fn resolve(&self, id: &str) -> String {
            use std::sync::atomic::Ordering::SeqCst;
            let now = self.in_flight.fetch_add(1, SeqCst) + 1;
            self.peak.fetch_max(now, SeqCst);
            // A real await point, so the executor is free to start the next
            // buffered future — without one, `buffered` would appear bounded at
            // 1 no matter what and the test would prove nothing.
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            self.in_flight.fetch_sub(1, SeqCst);
            format!("answered:{id}")
        }

        fn peak(&self) -> usize {
            self.peak.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("id-{i}")).collect()
    }

    // ═════════════════════════════════════════════════════════════════════
    // ARM 2 (`heal_content`) — batch consumption, driven by the mock resolver
    // ═════════════════════════════════════════════════════════════════════
    //
    // These run the REAL arm: same tracker, same apply half, same accounting.
    // Only the conductor is a mock, which is the seam L1 added for exactly this
    // reason — before it, the arm's failure routing was unreachable from a unit
    // test because it needed a live conductor.

    use crate::services::conductor_writes::BatchFailureReason;
    use crate::services::head_batch_resolver::{MockAnswer, MockHeadBatchResolver};

    /// Ids that are unique per test: `heal_backoff` and `contest_backoff` both
    /// hold PROCESS-WIDE ledgers, so two tests sharing an id can race each other
    /// (the 2026-08-08 gate flake). A per-test prefix removes the shared key
    /// entirely, which is stronger than serialising the tests.
    fn arm_ids(prefix: &str, n: usize) -> Vec<String> {
        (0..n).map(|i| format!("{prefix}-{i}")).collect()
    }

    async fn run_heal_content_arm(
        tracker: &mut GapTracker,
        resolver: &MockHeadBatchResolver,
    ) -> ContentHealOutcome {
        let pool = crate::test_util::test_pool();
        let hints = crate::services::head_adoption::PeerHeadHints::new();
        heal_content(
            tracker,
            &std::collections::HashMap::new(),
            &pool,
            &HealPacing::test_fast(),
            &hints,
            &std::collections::HashMap::new(),
            resolver,
            &ReadReceipts::default(),
        )
        .await
    }

    /// THE TRAP. `unattempted` ids were NEVER STARTED by the coordinator, so
    /// they are not failures in any sense — and `mark_failed` on them is a
    /// double harm:
    ///
    /// 1. it drains them from `pending`, so `update_caught_up` flips `caught_up`
    ///    TRUE for a sweep that healed nothing (the convergence forgery
    ///    `retry_exhausted_gaps_are_caught_up_but_not_converged` documents); and
    /// 2. it spends the retry budget that the cross-sweep `MissLedger` turns
    ///    into real exhaustion — poisoning ids the conductor declined to even
    ///    look at, for a condition (its own deadline) they did not cause.
    ///
    /// So: they stay pending, `failed` stays 0, and `caught_up` stays FALSE.
    #[tokio::test]
    async fn unattempted_ids_stay_pending_never_failed_and_cannot_forge_caught_up() {
        let ids = arm_ids("arm2-unattempted", 3);
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(ids.clone());

        let mock = MockHeadBatchResolver::new();
        for id in &ids {
            mock.seed_head(id, MockAnswer::Unattempted);
        }
        let out = run_heal_content_arm(&mut tracker, &mock).await;

        let c = tracker.counts();
        assert_eq!(
            c.failed, 0,
            "an id the coordinator NEVER STARTED must not spend a retry"
        );
        assert_eq!(c.pending, 3, "every unattempted id stays pending");
        assert_eq!(c.completed, 0);
        assert!(
            !c.caught_up,
            "a sweep that answered nothing must not claim the sweep is over"
        );
        assert_eq!(out.healed, 0);
        assert_eq!(out.conductor_missing, 0, "unattempted is NOT a miss");
    }

    /// ALLOWANCE AT EXECUTION, through the REAL content heal leg.
    ///
    /// The content arm is the one heal leg with a conductor seam
    /// (`HeadBatchResolver`); REA, collectives, participations and humans take
    /// an `HcClient` with no mock in front of it, so their receipts are pinned
    /// at the read call site by construction and exercised here only through
    /// the shared `ReadReceipts` contract. In particular the humans pre-pass
    /// database failure (c) cannot be driven without a conductor client; its
    /// guarantee is structural — the receipt loop sits AFTER
    /// `run_membership_pass`, and the pre-pass error arms return before it.
    #[tokio::test]
    async fn owed_reads_are_receipted_by_execution_through_the_real_heal_leg() {
        let stream = PROJECTION_INVENTORY_TABLE_CONTENT;
        let schedule = DormancySchedule::new(Duration::from_secs(60), Duration::from_secs(240));
        let mut ledger = MissLedger::with_schedule(schedule);
        let t0 = std::time::Instant::now();
        let missing = "owed-exec-missing".to_string();
        let backpressure = "owed-exec-backpressure".to_string();
        let unattempted = "owed-exec-unattempted".to_string();
        let replayed = "owed-exec-replayed".to_string();
        let ids = [&missing, &backpressure, &unattempted, &replayed];
        // Every id: fresh budget spent, rung 1 lapses, re-admitted for ONE read.
        let t1 = t0 + schedule.base;
        for id in ids {
            for _ in 0..MAX_RETRIES {
                assert_eq!(
                    ledger.admit_at(t0, stream, id, "ev", false),
                    Admission::Retry
                );
            }
            assert_eq!(
                ledger.admit_at(t0, stream, id, "ev", false),
                Admission::Exhausted
            );
            assert_eq!(
                ledger.admit_at(t1, stream, id, "ev", false),
                Admission::Retry
            );
        }
        // (d) a remembered missing verdict is replayed, not read.
        crate::services::heal_backoff::note_conductor_missing(&replayed);

        let mock = MockHeadBatchResolver::new();
        mock.seed_head(&missing, MockAnswer::Absent);
        mock.seed_head(
            &backpressure,
            MockAnswer::Failed(BatchFailureReason::PermitTimeout),
        );
        mock.seed_head(&unattempted, MockAnswer::Unattempted);
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(ids.iter().map(|id| (*id).clone()).collect());
        let receipts = ledger.read_receipts();
        let pool = crate::test_util::test_pool();
        let hints = crate::services::head_adoption::PeerHeadHints::new();
        heal_content(
            &mut tracker,
            &std::collections::HashMap::new(),
            &pool,
            &HealPacing::test_fast(),
            &hints,
            &std::collections::HashMap::new(),
            &mock,
            &receipts,
        )
        .await;
        crate::services::heal_backoff::note_resolved(&replayed);
        crate::services::heal_backoff::note_resolved(&missing);
        ledger.absorb_receipts();

        // (a) read, answered missing → receipted → dormant on rung 2.
        assert_eq!(
            ledger.admit_at(t1, stream, &missing, "ev", false),
            Admission::Exhausted
        );
        // (d) replayed verdict → consumed → dormant.
        assert_eq!(
            ledger.admit_at(t1, stream, &replayed, "ev", false),
            Admission::Exhausted
        );
        // (b) backpressure refusal and `unattempted` → NOT receipted → re-offered.
        assert_eq!(
            ledger.admit_at(t1, stream, &backpressure, "ev", false),
            Admission::Retry
        );
        assert_eq!(
            ledger.admit_at(t1, stream, &unattempted, "ev", false),
            Admission::Retry
        );
        let facts = ledger.take_sweep_facts_at(t1, stream);
        assert_eq!(facts.owed_reoffered, 2);
        assert_eq!(facts.owed_expired, 0);

        // (e) the backpressure id keeps being shed: MAX_OWED_REOFFERS offers in
        // all (one already spent above), then back to dormancy as if read.
        for _ in 1..MAX_OWED_REOFFERS {
            assert_eq!(
                ledger.admit_at(t1, stream, &backpressure, "ev", false),
                Admission::Retry
            );
        }
        assert_eq!(
            ledger.admit_at(t1, stream, &backpressure, "ev", false),
            Admission::Exhausted,
            "re-offer cap reached — dormant, no hot loop"
        );
        let facts = ledger.take_sweep_facts_at(t1, stream);
        assert_eq!(facts.owed_reoffered, (MAX_OWED_REOFFERS - 1) as usize);
        assert_eq!(facts.owed_expired, 1);
        // ...and the cap took it to the NEXT rung, not a reset.
        let lapse = t1 + schedule.window_for_id(&backpressure, 2);
        assert_eq!(
            ledger.admit_at(
                lapse - Duration::from_millis(1),
                stream,
                &backpressure,
                "ev",
                false
            ),
            Admission::Exhausted
        );
    }

    /// PER-ITEM `Failed` ROUTING BY REASON CLASS.
    ///
    /// Deterministic reasons are real facts about the id and follow the arm's
    /// existing failure accounting. Backpressure reasons say nothing about the
    /// id and must return it to pending — same trap as above, arriving by a
    /// different door.
    #[tokio::test]
    async fn per_item_failures_route_by_reason_class() {
        let mut tracker = GapTracker::new(MAX_RETRIES);
        let det_a = "arm2-route-det-wrong-id".to_string();
        let det_b = "arm2-route-det-record-shape".to_string();
        let bp_a = "arm2-route-bp-permit".to_string();
        let bp_b = "arm2-route-bp-transport".to_string();
        let bp_c = "arm2-route-bp-clock".to_string();
        let bp_d = "arm2-route-bp-unknown".to_string();
        let all = vec![
            det_a.clone(),
            det_b.clone(),
            bp_a.clone(),
            bp_b.clone(),
            bp_c.clone(),
            bp_d.clone(),
        ];
        tracker.discover(all.clone());

        let mock = MockHeadBatchResolver::new();
        mock.seed_head(
            &det_a,
            MockAnswer::Failed(BatchFailureReason::WrongContentId),
        );
        mock.seed_head(&det_b, MockAnswer::Failed(BatchFailureReason::RecordShape));
        mock.seed_head(&bp_a, MockAnswer::Failed(BatchFailureReason::PermitTimeout));
        mock.seed_head(&bp_b, MockAnswer::Failed(BatchFailureReason::Transport));
        mock.seed_head(
            &bp_c,
            MockAnswer::Failed(BatchFailureReason::ClockUnavailable),
        );
        mock.seed_head(&bp_d, MockAnswer::Failed(BatchFailureReason::Unknown));

        run_heal_content_arm(&mut tracker, &mock).await;

        let failed: std::collections::HashSet<String> = tracker.failed_ids().into_iter().collect();
        let pending: std::collections::HashSet<String> =
            tracker.pending_ids().into_iter().collect();

        for id in [&det_a, &det_b] {
            assert!(
                failed.contains(id),
                "{id}: a DETERMINISTIC refusal is a real per-id failure"
            );
            assert!(!pending.contains(id));
        }
        for id in [&bp_a, &bp_b, &bp_c, &bp_d] {
            assert!(
                pending.contains(id),
                "{id}: conductor BACKPRESSURE must return the id to pending"
            );
            assert!(
                !failed.contains(id),
                "{id}: marking it failed would burn MAX_RETRIES and poison the MissLedger \
                 against a condition the id did not cause"
            );
        }
    }

    /// Serializes the tests that assert on the process-wide
    /// `elohim_projection_heal_outcomes_total{stream="content",outcome="call_failed"}`
    /// counter — `PROJECTION_HEAL_OUTCOMES` is a `lazy_static` singleton
    /// shared by the WHOLE test binary, and `cargo test` runs tests in
    /// parallel by default, so this counter's value (and any before/after
    /// delta read against it) is NOT test-local. Without this lock a
    /// full-suite run pollutes an exact-delta assertion with another
    /// concurrently-running test's increments (observed under the full
    /// suite: a delta expected to be exactly the failed chunk's size came
    /// back 4 higher). Mirrors `SWEEP_GAUGE_LOCK` in `metrics.rs` for the
    /// same class of shared-counter test. Every test that triggers the
    /// content arm's CALL-LEVEL `Err` path (the only production site that
    /// writes this label pair) takes this lock, whether or not it reads the
    /// counter itself — a silent writer is just as much a pollution source
    /// as a racing reader.
    static CONTENT_CALL_FAILED_COUNTER_LOCK: tokio::sync::Mutex<()> =
        tokio::sync::Mutex::const_new(());

    /// A CALL-LEVEL infrastructure failure returns EVERY id to pending, with
    /// backoff (the bounded in-leg retry, then the next sweep). No id is marked
    /// failed — the conductor said nothing about any of them — and the leg sheds
    /// rather than hammering on.
    #[tokio::test]
    async fn a_call_level_failure_returns_every_id_to_pending_with_backoff() {
        let _guard = CONTENT_CALL_FAILED_COUNTER_LOCK.lock().await;
        let ids = arm_ids("arm2-callfail", 4);
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(ids.clone());

        let mock = MockHeadBatchResolver::new();
        // Three queued transient failures: `call_with_retry` (test_fast:
        // max_row_retries = 2) takes the initial attempt plus two backed-off
        // retries, so the whole retry ladder is exercised and still ends in Err.
        for _ in 0..3 {
            mock.fail_next_call(crate::error::StorageError::Timeout(
                "Websocket error: Timeout".into(),
            ));
        }
        let out = run_heal_content_arm(&mut tracker, &mock).await;

        let c = tracker.counts();
        assert_eq!(
            c.failed, 0,
            "a conductor that never answered has said nothing about any id"
        );
        assert_eq!(c.pending, 4, "every id in the batch returns to pending");
        assert_eq!(out.healed, 0);
        assert_eq!(
            mock.calls(),
            3,
            "the in-leg retry ladder ran (that IS the backoff), then the leg shed"
        );
    }

    /// B1 (drain cure): a call-level failure on the FIRST chunk must not shed
    /// the WHOLE leg when the circuit is CLOSED — later chunks are still
    /// attempted. Before the cure, an unconditional `break` in the `Err` arm
    /// made every leg a single-strike breaker regardless of `HealCircuit`.
    ///
    /// REVIEW FIX (F2): the original cut of this test queued 3 ANSWERED
    /// transient failures and asserted on `mock.calls()`, but
    /// `resolve_pipeline` runs `fanout=2` chunks CONCURRENTLY — the 3 queued
    /// failures can split 2/1 across two in-flight chunks' OWN in-leg retry
    /// ladders (`call_with_retry`, `max_row_retries=2` ⇒ 3 attempts), so
    /// NEITHER chunk necessarily exhausted to `Err`; the failures likely
    /// never reached the `Err` arm at all, making the assertions vacuous.
    /// This recut fixes that by using a SYNTHETIC per-attempt-timeout
    /// failure instead — see `is_synthetic_attempt_timeout` /
    /// `should_retry_attempt` — which is NEVER retried in-leg, so one
    /// queued failure maps 1:1 to exactly one failed chunk with no
    /// interleaving ambiguity. EMPIRICALLY VERIFIED red on the pre-B1 shape:
    /// this exact test body, run against the Err arm's unconditional `break`
    /// restored (the B1 hunk reverted locally, then re-applied), FAILS —
    /// `conductor_missing` never rises past what the fanout=2 chunks already
    /// in flight can carry, so `call_failed_delta + conductor_missing < 300`.
    #[tokio::test]
    async fn a_failed_first_chunk_does_not_prevent_a_later_chunk_from_being_attempted() {
        let _guard = CONTENT_CALL_FAILED_COUNTER_LOCK.lock().await;
        // Enough ids to guarantee multiple chunks even at the AIMD batch-size
        // ceiling (128) — mirrors `the_batch_arm_respects_its_fanout_ceiling`.
        let ids = arm_ids("arm2-b1-continue", 300);
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(ids.clone());

        let mock = MockHeadBatchResolver::new();
        mock.fail_next_call(synthetic_timeout_err());

        let before_call_failed = crate::metrics::PROJECTION_HEAL_OUTCOMES
            .with_label_values(&["content", "call_failed"])
            .get();

        let mut pacing = HealPacing::test_fast();
        // High enough that this ONE failure never opens it — the circuit
        // staying CLOSED is exactly the condition B1 proves continuation
        // under (a genuinely OPEN circuit is covered separately below by
        // `the_circuit_still_sheds_the_leg_once_it_opens`).
        pacing.circuit_timeout_threshold = 10;

        let pool = crate::test_util::test_pool();
        let hints = crate::services::head_adoption::PeerHeadHints::new();
        let out = heal_content(
            &mut tracker,
            &std::collections::HashMap::new(),
            &pool,
            &pacing,
            &hints,
            &std::collections::HashMap::new(),
            &mock,
            &ReadReceipts::default(),
        )
        .await;

        let call_failed_delta = crate::metrics::PROJECTION_HEAL_OUTCOMES
            .with_label_values(&["content", "call_failed"])
            .get()
            - before_call_failed;

        // A4 coverage: the Err arm must bump the CallFailed outcome counter
        // by exactly the failed chunk's size.
        assert!(
            call_failed_delta > 0,
            "the one synthetic-timeout chunk must bump the CallFailed outcome counter"
        );
        // The failed chunk can carry at most the AIMD ceiling (128) ids, so
        // AT LEAST 300 - 128 = 172 ids must have reached a LATER, successful
        // chunk (default Absent answers → conductor_missing) — a bound old
        // (pre-B1) code could never clear: an unconditional `break` on the
        // first Err sheds the rest of the leg immediately, at most the
        // fanout=2 chunks already dispatched, nowhere near 172.
        assert!(
            out.conductor_missing >= 300 - 128,
            "later chunks were attempted and answered (conductor_missing={}) — old code \
             would shed the leg on the first Err and never get here",
            out.conductor_missing
        );
        // Every id is accounted for by exactly one of the two outcomes: no
        // id is seeded `MockAnswer::Unattempted` in this scenario, so the
        // failed chunk (call_failed) and every later chunk (conductor_missing,
        // all default Absent) must partition the full 300.
        assert_eq!(
            call_failed_delta as usize + out.conductor_missing,
            300,
            "call_failed + conductor_missing must account for every id"
        );
    }

    /// B1's other half: the circuit still sheds the leg once it actually
    /// OPENS (consecutive SYNTHETIC per-attempt timeouts past
    /// `circuit_timeout_threshold`) — the shed trigger moved from "1 failure"
    /// to "the circuit says so", it did not disappear.
    #[tokio::test]
    async fn the_circuit_still_sheds_the_leg_once_it_opens() {
        let _guard = CONTENT_CALL_FAILED_COUNTER_LOCK.lock().await;
        let ids = arm_ids("arm2-b1-circuit-open", 300);
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(ids.clone());

        let mock = MockHeadBatchResolver::new();
        // A generous supply of SYNTHETIC per-attempt-timeout failures (the
        // ONLY class `HealCircuit` counts — see `synthetic_timeout_err` above).
        // The marker text is what `is_synthetic_attempt_timeout` matches on,
        // so `call_with_retry` never spends an in-leg retry on any of these
        // (one `fail_next_call` = one chunk = one circuit strike).
        for _ in 0..50 {
            mock.fail_next_call(synthetic_timeout_err());
        }
        let mut pacing = HealPacing::test_fast();
        pacing.circuit_timeout_threshold = 3;

        let pool = crate::test_util::test_pool();
        let hints = crate::services::head_adoption::PeerHeadHints::new();
        heal_content(
            &mut tracker,
            &std::collections::HashMap::new(),
            &pool,
            &pacing,
            &hints,
            &std::collections::HashMap::new(),
            &mock,
            &ReadReceipts::default(),
        )
        .await;

        assert!(
            mock.calls() < ids.len(),
            "the circuit must shed the rest of the leg well before every id is asked \
             (calls={}, ids={})",
            mock.calls(),
            ids.len()
        );
        assert!(
            tracker.counts().pending > 0,
            "shed ids stay pending, resumed next sweep"
        );
    }

    /// FAN-OUT CEILING, proven on the real arm: at most
    /// `HealPacing::head_batch_fanout` (2) conductor calls in flight, down from
    /// the single-id leg's 8. Each call now carries many ids, so the concurrency
    /// must come DOWN — holding 8 would multiply the conductor's load by the
    /// batch size, which the write-guard constraint forbids.
    #[tokio::test]
    async fn the_batch_arm_respects_its_fanout_ceiling() {
        // Enough ids to fill several chunks even at the AIMD ceiling (128).
        let ids = arm_ids("arm2-fanout", 600);
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(ids.clone());

        let mock = MockHeadBatchResolver::new();
        mock.set_latency(Duration::from_millis(15));
        run_heal_content_arm(&mut tracker, &mock).await;

        assert!(
            mock.peak_in_flight() <= HealPacing::test_fast().head_batch_fanout,
            "the arm ran {} batch calls concurrently against a fan-out of {}",
            mock.peak_in_flight(),
            HealPacing::test_fast().head_batch_fanout
        );
        assert!(
            mock.calls() >= 2,
            "the test must actually produce multiple chunks to bound"
        );
        assert_eq!(
            mock.ids_asked(),
            600,
            "every pending id must be carried by exactly one batch"
        );
    }

    /// The round-trip collapse itself, stated as an assertion rather than a
    /// hope: 600 ids cost far fewer than 600 conductor calls. This is the whole
    /// L1 claim, and it is the number `elohim_head_batch_ids_total /
    /// elohim_head_batch_calls_total` publishes live.
    #[tokio::test]
    async fn the_batch_arm_collapses_round_trips() {
        let ids = arm_ids("arm2-collapse", 600);
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(ids.clone());
        let mock = MockHeadBatchResolver::new();
        run_heal_content_arm(&mut tracker, &mock).await;
        assert!(
            mock.calls() * 8 <= 600,
            "600 ids cost {} conductor calls — the batch is not collapsing round-trips",
            mock.calls()
        );
    }

    /// IN-ORDER APPLY over the new unit. The apply half stays the sequential
    /// body it always was only if chunks arrive in the order they were composed;
    /// an unordered pipeline would silently reorder every tracker mutation
    /// against the discovery order.
    #[tokio::test]
    async fn the_chunk_pipeline_yields_chunks_in_order() {
        use futures::stream::StreamExt as _;
        let chunks: Vec<Vec<String>> = (0..10).map(|i| vec![format!("chunk-{i}")]).collect();
        // INVERTED latency: the first chunk is the slowest, so an unordered
        // pipeline would surface it last.
        let out: Vec<(Vec<String>, usize)> = resolve_pipeline(&chunks, 8, |chunk| {
            let chunk = chunk.clone();
            async move {
                let rank: u64 = chunk[0]
                    .rsplit('-')
                    .next()
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0);
                tokio::time::sleep(Duration::from_millis(22 - rank * 2)).await;
                rank as usize
            }
        })
        .collect()
        .await;
        let order: Vec<usize> = out.into_iter().map(|(_, rank)| rank).collect();
        assert_eq!(order, (0..10).collect::<Vec<_>>());
    }

    /// A batch that answers `Absent` for every id must behave EXACTLY like the
    /// single-id `Ok(None)` arm did: counted as conductor-missing, marked
    /// failed (the honest "we did not heal it"), and offered to the ghost sweep.
    /// This is the behaviour-preservation half of the restructure.
    #[tokio::test]
    async fn an_all_absent_batch_reproduces_the_conductor_missing_arm() {
        let ids = arm_ids("arm2-absent", 5);
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(ids.clone());
        let mock = MockHeadBatchResolver::new(); // default answer is Absent
        let out = run_heal_content_arm(&mut tracker, &mock).await;

        assert_eq!(out.conductor_missing, 5);
        assert_eq!(out.ghost_candidates.len(), 5);
        assert_eq!(tracker.counts().failed, 5);
        assert_eq!(tracker.counts().pending, 0);
    }

    /// C6a, the whole of lever 1's safety claim: the leg may have at most
    /// `fanout` conductor round-trips in flight. Exceeding it would stack load on
    /// the one saturated resource the entire pacing layer exists to protect.
    #[tokio::test]
    async fn the_resolve_pipeline_respects_its_fanout_bound() {
        use futures::stream::StreamExt as _;
        let pool = ids(24);
        let probe = ConcurrencyProbe::default();
        let out: Vec<(String, String)> = resolve_pipeline(&pool, 4, |id| probe.resolve(id))
            .collect()
            .await;

        assert_eq!(
            out.len(),
            pool.len(),
            "every id must be resolved exactly once"
        );
        assert!(
            probe.peak() <= 4,
            "the pipeline ran {} resolves concurrently against a fanout of 4",
            probe.peak()
        );
        assert!(
            probe.peak() > 1,
            "the pipeline never actually overlapped — a lever that does not fan out is not a \
             throughput lever, and this is the assertion that would catch a `buffered` that \
             silently degraded to sequential"
        );
    }

    /// The OFF switch, proven rather than asserted: `fanout = 1` is the
    /// pre-lever sequential leg, one resolve at a time.
    #[tokio::test]
    async fn a_fanout_of_one_is_the_sequential_leg() {
        use futures::stream::StreamExt as _;
        let pool = ids(6);
        let probe = ConcurrencyProbe::default();
        let out: Vec<(String, String)> = resolve_pipeline(&pool, 1, |id| probe.resolve(id))
            .collect()
            .await;
        assert_eq!(out.len(), pool.len());
        assert_eq!(
            probe.peak(),
            1,
            "fanout 1 must reproduce the sequential leg exactly"
        );
    }

    /// IN-ORDER delivery is what lets the apply half stay the sequential body it
    /// always was. If this ever became unordered, the tracker mutations and the
    /// candidate lists would silently reorder against the discovery order.
    #[tokio::test]
    async fn the_resolve_pipeline_yields_in_order() {
        use futures::stream::StreamExt as _;
        let pool = ids(12);
        // Deliberately INVERTED latency: the first id is the slowest, so an
        // unordered pipeline would surface it last.
        let out: Vec<(String, String)> = resolve_pipeline(&pool, 8, |id| {
            let id = id.clone();
            async move {
                let rank: u64 = id
                    .rsplit('-')
                    .next()
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0);
                tokio::time::sleep(std::time::Duration::from_millis(24 - rank * 2)).await;
                id
            }
        })
        .collect()
        .await;

        let order: Vec<String> = out.into_iter().map(|(id, _)| id).collect();
        assert_eq!(order, pool, "answers must arrive in input order");
    }

    /// LEVER 2 IS NOT AN EXCLUSION. A replayed id must land in exactly the same
    /// three places the live `Ok(None)` arm puts it — most importantly the adopt
    /// candidate list, which carries its `try_obey_visible_election` probe, the
    /// only arm that converges this class.
    #[test]
    fn a_replayed_id_gets_the_missing_arms_full_effect() {
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(vec!["hinted".to_string(), "unhinted".to_string()]);
        let mut hints = crate::services::head_adoption::PeerHeadHints::new();
        hints.insert(
            "hinted".to_string(),
            crate::services::head_adoption::PeerHeadHint::sole(
                "uhCkk-head".into(),
                None,
                "peer".into(),
            ),
        );
        let mut ghosts = Vec::new();
        let mut adopts = Vec::new();

        let missing = apply_replayed_missing(
            &["hinted".to_string(), "unhinted".to_string()],
            &mut tracker,
            &hints,
            &mut ghosts,
            &mut adopts,
        );

        assert_eq!(missing, 2, "both ids count as conductor-missing");
        assert_eq!(
            ghosts,
            vec!["hinted".to_string(), "unhinted".to_string()],
            "a replay must still feed the ghost sweep"
        );
        assert_eq!(
            adopts.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["hinted"],
            "the peer-hinted id keeps its adopt/obey probe; the unhinted one has no peer to \
             adopt from — exactly the live arm's rule"
        );
        assert!(
            adopts[0].head.is_none(),
            "no head was resolved, so the candidate must carry the honest `Unresolved` \
             provenance rather than a borrowed one"
        );
    }

    /// THE LIE THIS LEVER MUST NEVER TELL, and the reason lever 1 needs it
    /// asserted rather than assumed.
    ///
    /// A leg that never finished masked the documented "converged softness":
    /// with ~160 of ~2 894 ids touched per sweep, the untouched remainder held
    /// `pending` non-empty and `caught_up`/`converged` false for free. Fan-out
    /// makes the leg finish, so `pending` legitimately empties every sweep — and
    /// from that point the ONLY thing standing between a fully conductor-missing
    /// corpus and a green `converged` is the honesty floor's `failed` term.
    ///
    /// So this asserts both halves: a replay `mark_failed`s (never
    /// `mark_completed`s), AND that failure still blocks the published
    /// `converged` gauge. `mark_completed` here would drain `pending`, satisfy
    /// `caught_up`, clear the `failed` blocker, and turn a throughput lever into
    /// a forgery of the one gauge the fleet is judged on.
    #[test]
    fn a_replayed_id_is_never_marked_completed() {
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(vec!["gap".to_string()]);
        let hints = crate::services::head_adoption::PeerHeadHints::new();

        apply_replayed_missing(
            &["gap".to_string()],
            &mut tracker,
            &hints,
            &mut Vec::new(),
            &mut Vec::new(),
        );
        tracker.update_caught_up();

        let counts = tracker.counts();
        assert_eq!(
            counts.completed, 0,
            "a replay heals nothing and must claim nothing"
        );
        assert_eq!(
            counts.failed, 1,
            "the id stays an honest failure, re-discovered next sweep"
        );
        assert!(
            counts.caught_up,
            "the leg genuinely processed everything it discovered — caught_up is the honest \
             reading of that, and it is why the `failed` term below has to carry the weight"
        );
        assert_eq!(
            crate::metrics::converged_gauge_value(&counts, 0, true),
            0,
            "a sweep whose only outcome was replayed conductor-misses has NOT converged; the \
             honesty floor's `failed` term must keep the gauge at 0 even though `pending` is \
             now empty and no divergence is actionable"
        );
    }

    /// The empty case must cost nothing: an empty replay list is the converged
    /// corpus, and it must not touch the tracker or the candidate lists at all.
    #[test]
    fn an_empty_replay_list_changes_nothing() {
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(vec!["gap".to_string()]);
        let hints = crate::services::head_adoption::PeerHeadHints::new();
        let mut ghosts = Vec::new();
        let mut adopts = Vec::new();

        let missing = apply_replayed_missing(&[], &mut tracker, &hints, &mut ghosts, &mut adopts);

        assert_eq!(missing, 0);
        assert!(ghosts.is_empty() && adopts.is_empty());
        assert_eq!(
            tracker.counts().pending,
            1,
            "the id is untouched and still pending"
        );
    }

    // ═════════════════════════════════════════════════════════════════════
    // GHOST-WITNESS PHASE 1 — the election batch, driven by the mock resolver
    // ═════════════════════════════════════════════════════════════════════

    /// A ghost row as the candidate query returns it: `(id, reach, content_type)`.
    fn ghost_row(id: &str) -> (String, String, String) {
        (id.to_string(), "public".to_string(), "concept".to_string())
    }

    /// PHASE 1 SCOPE. The batch must ask for exactly the ids the per-item loop
    /// will actually hand to the pre-flight — no more (a guarded-away row would
    /// buy an election nobody reads) and no fewer (a missing id silently
    /// degrades to `unresolved()` and loses its obey chance for the tick).
    ///
    /// The two guards replayed here are the loop's own, and the cap is the
    /// loop's own; this test is what keeps the two in step, since they are
    /// written in two places.
    #[test]
    fn ghost_probe_ids_scopes_the_batch_to_the_rows_the_loop_will_reach() {
        let ghosts = vec![
            ghost_row("keep-a"),
            // Non-canonical reach: the loop `continue`s before the pre-flight,
            // so an election for it would be bought and never read.
            (
                "skip-reach".to_string(),
                "not-a-reach".to_string(),
                "concept".to_string(),
            ),
            // Non-canonical content_type: same, by the sibling guard.
            (
                "skip-type".to_string(),
                "public".to_string(),
                "not-a-type".to_string(),
            ),
            ghost_row("keep-b"),
            // Beyond the cap — this tick never reaches it at all.
            ghost_row("over-cap"),
        ];

        let probed = ghost_probe_ids(&ghosts, 4);

        assert_eq!(
            probed,
            vec!["keep-a".to_string(), "keep-b".to_string()],
            "only the rows that survive BOTH guards inside the tick's slice are paid for, \
             in the sweep's own order"
        );
        // The cap is the loop's `take`, not a filter applied after it: an
        // over-cap row is excluded even though it would pass both guards.
        assert!(
            !probed.contains(&"over-cap".to_string()),
            "witness_max_per_tick bounds the batch exactly as it bounds the loop"
        );
        let attested = vec![
            ("att".into(), "commons".into(), "attestation:mastery".into()),
            ghost_row("eligible"),
        ];
        assert_eq!(ghost_probe_ids(&attested, 1), vec!["eligible".to_string()]);
    }

    /// THE WHOLE POINT. A tick of N ghosts costs ONE batched conductor call, not
    /// N single-id `resolve_canonical_election` round-trips on the interactive
    /// lane. N is the AIMD floor here so the assertion holds wherever the
    /// process-wide controller currently sits (it can only be >= the floor).
    #[tokio::test]
    async fn the_ghost_tick_buys_its_elections_in_one_batched_call_not_one_per_ghost() {
        let n = crate::p2p::reconcile_rails::BATCH_SIZE_FLOOR;
        let ghosts: Vec<(String, String, String)> = arm_ids("ghost-batch", n)
            .iter()
            .map(|id| ghost_row(id))
            .collect();
        let probe_ids = ghost_probe_ids(&ghosts, WITNESS_MAX_PER_TICK);
        assert_eq!(
            probe_ids.len(),
            n,
            "every ghost in the tick is probe-eligible"
        );

        let mock = MockHeadBatchResolver::new();
        let elections =
            batch_probe_elections(&mock, &HealPacing::test_fast(), &probe_ids, "ghost-witness")
                .await;

        assert_eq!(
            mock.calls(),
            1,
            "N ghosts must cost ONE batched call — the pre-batch arm spent N interactive \
             single-id election probes per tick, up to WITNESS_MAX_PER_TICK"
        );
        assert_eq!(mock.ids_asked(), n, "and that one call carries every id");
        assert_eq!(
            elections.len(),
            n,
            "the mock's default answer is Absent, which is an ANSWER — every id is in the map"
        );
        for id in &probe_ids {
            assert!(
                matches!(
                    election_resolve_for(&elections, id),
                    crate::services::head_adoption::ElectionResolve::Resolved(
                        seam_contracts::Answer::Absent
                    )
                ),
                "{id}: an answered no-election is the honest observed absence, exactly the \
                 old single-id `Ok(None)` arm"
            );
        }
        // An empty tick must not touch the conductor at all.
        let none =
            batch_probe_elections(&mock, &HealPacing::test_fast(), &[], "ghost-witness").await;
        assert!(none.is_empty());
        assert_eq!(mock.calls(), 1, "an empty ghost tick costs no round-trip");
    }

    /// THE DEGRADATION, asserted rather than assumed. An id the batch never
    /// answered for must be ABSENT from the map, and the shared mapping must
    /// turn that absence into `unresolved()` — the single-id `Err` routing
    /// verbatim (fall through to the normal decision, retried next sweep).
    ///
    /// The two failures this pins:
    ///
    /// 1. a SILENT DROP — mapping a never-answered id to `observed(None)` would
    ///    claim "the conductor says there is no election" on evidence that does
    ///    not exist, and the obey arm would stop looking; and
    /// 2. a PER-ID `Probe` FALLBACK — which would re-spend exactly the
    ///    interactive round-trips this arm removed, on a conductor that had just
    ///    declined to answer a batch.
    #[tokio::test]
    async fn a_ghost_the_batch_never_answered_for_degrades_to_unresolved_not_a_silent_drop() {
        let ids = arm_ids("ghost-unattempted", 4);
        let (answered, unattempted) = (&ids[..2], &ids[2..]);

        let mock = MockHeadBatchResolver::new();
        // One id carries a real election, one is an honest observed absence
        // (the mock's default), and the last two were NEVER STARTED.
        mock.seed_election(
            &answered[0],
            MockAnswer::Present(crate::services::conductor_writes::CanonicalElectionWire {
                winner_target: "uhCkkghost-winner".into(),
                canonical_declared_at: 42,
                canonical_earned: true,
                canonical_link_hash: None,
                canonical_ordering_hash: None,
                // Additive on the wire (7e17a2d96); this fixture is about the
                // ghost/unattempted arm, so the earned winner stands with no
                // staging candidate beneath it.
                staging_candidate: None,
                staging_candidate_declared_at: None,
                winner_author: None,
            }),
        );
        for id in unattempted {
            mock.seed_election(id, MockAnswer::Unattempted);
        }

        let elections =
            batch_probe_elections(&mock, &HealPacing::test_fast(), &ids, "ghost-witness").await;

        assert!(
            matches!(
                election_resolve_for(&elections, &answered[0]),
                crate::services::head_adoption::ElectionResolve::Resolved(
                    seam_contracts::Answer::Present(_)
                )
            ),
            "a visible election is handed to the pre-flight to obey"
        );
        assert!(
            matches!(
                election_resolve_for(&elections, &answered[1]),
                crate::services::head_adoption::ElectionResolve::Resolved(
                    seam_contracts::Answer::Absent
                )
            ),
            "an answered no-election stays an observed absence"
        );
        for id in unattempted {
            assert!(
                !elections.contains_key(id.as_str()),
                "{id}: a never-started id establishes nothing, so it must not be in the map"
            );
            assert!(
                matches!(
                    election_resolve_for(&elections, id),
                    crate::services::head_adoption::ElectionResolve::Resolved(
                        seam_contracts::Answer::Unreachable
                    )
                ),
                "{id}: absence-from-the-map must route as `unresolved()` — never as an \
                 observed absence, and never back to a per-id conductor probe"
            );
        }
    }

    // ── REA settled-verdict replay (2026-09-20) ─────────────────────────────
    //
    // The seam under test is `partition_rea_gap_ids` + `apply_remembered_rea_refusals`
    // + `services::rea_verdict_backoff`, not `heal_rea` itself: `heal_rea` takes an
    // `Arc<HcClient>` and this crate has no mocking seam in front of the conductor
    // websocket, so "issues ZERO conductor reads" is asserted where the decision is
    // actually made — an id costs a `get_rea_commitment` iff `partition_rea_gap_ids`
    // returns it in the `to_read` vector, which is the single expression the leg
    // iterates.

    /// Serializes the REA-verdict tests: they share the ONE process-global
    /// ledger with `services::rea_verdict_backoff`'s own tests, and a sibling's
    /// reset landing mid-test would wipe an entry under it.
    static REA_VERDICT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn rea_verdict_exclusive() -> std::sync::MutexGuard<'static, ()> {
        REA_VERDICT_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn evidence_map(pairs: &[(&str, &str)]) -> std::collections::HashMap<String, String> {
        pairs
            .iter()
            .map(|(id, ev)| ((*id).to_string(), (*ev).to_string()))
            .collect()
    }

    const REA_W: std::time::Duration = std::time::Duration::from_secs(600);

    #[test]
    fn recent_lifecycle_changes_are_claimed_before_1146_missing_records() {
        let _g = rea_verdict_exclusive();
        crate::services::rea_verdict_backoff::reset_for_test();
        let missing: Vec<String> = (0..1146).map(|i| format!("missing-native:{i}")).collect();
        let cancellation = "recent-cancellation".to_string();
        let anchor_change = "recent-anchor-change".to_string();
        let divergent =
            std::collections::HashSet::from([cancellation.clone(), anchor_change.clone()]);
        // Deliberately put the two changes after the entire measured miss
        // backlog. A short leg can afford only its first claim.
        let mut pending = missing.clone();
        pending.extend([cancellation.clone(), anchor_change.clone()]);
        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(pending.clone());
        let (to_read, remembered) = partition_rea_gap_ids(
            pending,
            &divergent,
            &std::collections::HashMap::new(),
            REA_W,
        );
        assert_eq!(to_read[0], cancellation);
        assert_eq!(to_read[1], anchor_change);
        assert_eq!(&to_read[2..], missing.as_slice());
        assert!(remembered.is_empty());
        assert_eq!(tracker.counts().pending, 1148);
        // Scheduling has not accepted carried lifecycle state. Completion
        // still belongs to the existing own-conductor verification path.
        assert!(tracker.wants(&cancellation));
        tracker.mark_completed(&cancellation);
        assert!(missing.iter().all(|id| tracker.wants(id)));
        let (next, _) = partition_rea_gap_ids(
            tracker.pending_ids(),
            &divergent,
            &std::collections::HashMap::new(),
            REA_W,
        );
        assert_eq!(next[0], anchor_change);
        assert_eq!(next.len(), 1147);
        assert!(missing.iter().all(|id| next.contains(id)));
    }

    /// THE MEASURED DEFECT, as one assertion. At rest, discovery re-enqueues the
    /// same divergent commitment every sweep and the heal leg re-reads it from
    /// the OWN conductor to reach the verdict it already reached — 80-120
    /// `get_rea_commitment` calls/min/node with nobody authoring anything.
    ///
    /// Sweep 2 must issue ZERO conductor reads for that id.
    #[test]
    fn a_verdict_is_not_re_read_while_its_evidence_is_unchanged() {
        let _g = rea_verdict_exclusive();
        crate::services::rea_verdict_backoff::reset_for_test();
        let id = "heal-rea:settled";
        let ev = evidence_map(&[(id, "peerAnchor|active|localAnchor|active")]);

        // Sweep 1: nothing is remembered, so the id costs a round-trip.
        let (to_read, remembered) = partition_rea_gap_ids(
            vec![id.to_string()],
            &std::collections::HashSet::new(),
            &ev,
            REA_W,
        );
        assert_eq!(to_read, vec![id.to_string()]);
        assert!(remembered.is_empty());

        // ...which returns `NoAdvance`, and the leg books it.
        crate::services::rea_verdict_backoff::note_settled(
            id,
            "peerAnchor|active|localAnchor|active",
            crate::metrics::ReaHealSkip::NoAdvance,
        );

        // Sweep 2, nothing changed anywhere: ZERO reads.
        let (to_read, remembered) = partition_rea_gap_ids(
            vec![id.to_string()],
            &std::collections::HashSet::new(),
            &ev,
            REA_W,
        );
        assert!(
            to_read.is_empty(),
            "a verdict the leg already adjudicated must cost no conductor read while the \
             evidence that produced it is unchanged"
        );
        assert_eq!(
            remembered,
            vec![(id.to_string(), crate::metrics::ReaHealSkip::NoAdvance)],
            "the replay must carry the SAME verdict, so it can be booked identically"
        );
    }

    /// Exit (1) at the leg seam: the peer that made this id divergent now
    /// advertises something else, so the remembered verdict cannot speak to it
    /// and the id is re-read on the very next sweep.
    #[test]
    fn changed_peer_evidence_re_admits_the_id() {
        let _g = rea_verdict_exclusive();
        crate::services::rea_verdict_backoff::reset_for_test();
        let id = "heal-rea:peer-moved";
        crate::services::rea_verdict_backoff::note_settled(
            id,
            "anchorA|active|anchorL|active",
            crate::metrics::ReaHealSkip::NoAdvance,
        );

        for moved in [
            "anchorZ|active|anchorL|active",  // a different advertised anchor
            "anchorA|settled|anchorL|active", // a graduation at the same anchor
            "||anchorL|active",               // the advertiser went away
        ] {
            let (to_read, remembered) = partition_rea_gap_ids(
                vec![id.to_string()],
                &std::collections::HashSet::new(),
                &evidence_map(&[(id, moved)]),
                REA_W,
            );
            assert_eq!(
                to_read,
                vec![id.to_string()],
                "{moved}: changed peer evidence must re-admit the id on the NEXT sweep, not at \
                 window expiry"
            );
            assert!(remembered.is_empty());
        }
    }

    /// Exit (2) at the leg seam: the local row moved under the remembered
    /// verdict (an HTTP update, the commitment-signal worker), so the refusal is
    /// about a row that no longer exists in that shape.
    #[test]
    fn a_changed_local_row_re_admits_the_id() {
        let _g = rea_verdict_exclusive();
        crate::services::rea_verdict_backoff::reset_for_test();
        let id = "heal-rea:local-moved";
        crate::services::rea_verdict_backoff::note_settled(
            id,
            "anchorA|active|anchorL|active",
            crate::metrics::ReaHealSkip::ConductorBehind,
        );

        for moved in [
            "anchorA|active|anchorL|cancelled", // local standing graduated
            "anchorA|active|anchorQ|active",    // local anchor advanced
        ] {
            let (to_read, _) = partition_rea_gap_ids(
                vec![id.to_string()],
                &std::collections::HashSet::new(),
                &evidence_map(&[(id, moved)]),
                REA_W,
            );
            assert_eq!(
                to_read,
                vec![id.to_string()],
                "{moved}: a local write must re-admit the id immediately"
            );
        }
    }

    /// Exit (3) at the leg seam: a deferral, never an exclusion. Window 0 is the
    /// OFF switch and restores the pre-fix leg — every gap costs a read.
    #[test]
    fn the_window_lapsing_re_admits_the_id() {
        let _g = rea_verdict_exclusive();
        crate::services::rea_verdict_backoff::reset_for_test();
        let id = "heal-rea:expires";
        let ev = evidence_map(&[(id, "a|b|c|d")]);
        crate::services::rea_verdict_backoff::note_settled(
            id,
            "a|b|c|d",
            crate::metrics::ReaHealSkip::NoAdvance,
        );
        assert!(partition_rea_gap_ids(
            vec![id.to_string()],
            &std::collections::HashSet::new(),
            &ev,
            REA_W
        )
        .0
        .is_empty());

        std::thread::sleep(std::time::Duration::from_millis(5));
        let (to_read, _) = partition_rea_gap_ids(
            vec![id.to_string()],
            &std::collections::HashSet::new(),
            &ev,
            std::time::Duration::from_millis(1),
        );
        assert_eq!(
            to_read,
            vec![id.to_string()],
            "an elapsed window must re-admit with no intervention"
        );

        crate::services::rea_verdict_backoff::note_settled(
            id,
            "a|b|c|d",
            crate::metrics::ReaHealSkip::NoAdvance,
        );
        let (to_read, _) = partition_rea_gap_ids(
            vec![id.to_string()],
            &std::collections::HashSet::new(),
            &ev,
            std::time::Duration::ZERO,
        );
        assert_eq!(
            to_read,
            vec![id.to_string()],
            "window 0 is the OFF switch — it must read every divergent id every sweep"
        );
    }

    /// The vocabulary is NARROW on purpose. Only the two verdicts whose own
    /// comments say re-reading cannot resolve them are remembered; every other
    /// outcome keeps costing a round-trip because the next read genuinely can
    /// answer differently.
    ///
    /// Asserted against the CLOSED metrics vocabulary so a later variant cannot
    /// be added without this test being read: `ReaHealSkip::ALL` is the whole
    /// set of things `partition_rea_gap_ids` can ever hand back.
    #[test]
    fn only_unresolvable_verdicts_are_remembered() {
        use seam_contracts::ReasonLabel as _;
        let _g = rea_verdict_exclusive();
        crate::services::rea_verdict_backoff::reset_for_test();

        assert_eq!(
            crate::metrics::ReaHealSkip::ALL.len(),
            2,
            "only NoAdvance and ConductorBehind may be replayed — Advanced, DeferredRace, \
             Ok(None) and every error path must keep re-reading the conductor"
        );
        let labels: Vec<&str> = crate::metrics::ReaHealSkip::ALL
            .iter()
            .map(|v| v.label())
            .collect();
        assert_eq!(labels, vec!["no_advance", "conductor_behind"]);

        // And each one round-trips through the ledger under its own class, so a
        // replay reproduces the arm it stands in for rather than flattening both
        // into one refusal.
        for verdict in crate::metrics::ReaHealSkip::ALL {
            let id = format!("heal-rea:vocab:{}", verdict.label());
            crate::services::rea_verdict_backoff::note_settled(&id, "a|b|c|d", *verdict);
            let (to_read, remembered) = partition_rea_gap_ids(
                vec![id.clone()],
                &std::collections::HashSet::new(),
                &evidence_map(&[(id.as_str(), "a|b|c|d")]),
                REA_W,
            );
            assert!(to_read.is_empty());
            assert_eq!(remembered, vec![(id, *verdict)]);
        }
    }

    /// THE HONESTY FLOOR. A skipped id must be adjudicated EXACTLY as the arm it
    /// replaces adjudicates it: `mark_completed` on the per-sweep tracker (so
    /// `caughtUp` reads the same) and one count into `divergent_refused` (so
    /// `converged` and `/p2p/status` read the same). Skipping the call must not
    /// make the node look more converged — nor less — than re-reading would have.
    ///
    /// Pinned against a hand-run of the real arms rather than a restatement:
    /// `sweep_arm`'s `mark_completed` leg is what both `Refreshed` and
    /// `ConductorBehind` do, and the counts must match id-for-id.
    #[test]
    fn a_skipped_id_is_still_counted_as_adjudicated_divergence() {
        let _g = rea_verdict_exclusive();
        crate::services::rea_verdict_backoff::reset_for_test();
        let ids = ["heal-rea:honest:a", "heal-rea:honest:b"];
        let remembered: Vec<(String, crate::metrics::ReaHealSkip)> = vec![
            (ids[0].to_string(), crate::metrics::ReaHealSkip::NoAdvance),
            (
                ids[1].to_string(),
                crate::metrics::ReaHealSkip::ConductorBehind,
            ),
        ];

        let mut tracker = GapTracker::new(MAX_RETRIES);
        tracker.discover(ids.iter().map(|s| (*s).to_string()).collect());
        let refused = apply_remembered_rea_refusals(&remembered, &mut tracker);
        tracker.update_caught_up();
        let replayed_counts = tracker.counts();

        assert_eq!(
            refused,
            ids.len(),
            "every replayed refusal must contribute to `divergent_refused` exactly as the arm \
             it replaces does — under-counting makes the node look LESS converged than the \
             read would have"
        );
        // Byte-for-byte the arm that WOULD have run: both replayed verdicts
        // `mark_completed`, which is `sweep_arm(.., heal_ok = true)`.
        assert_eq!(
            replayed_counts,
            sweep_arm(&ids, true),
            "a replayed sweep's gap counts — pending, completed, failed, caught_up, exhausted, \
             converged — must be identical to the same sweep with the conductor reads made"
        );
        assert_eq!(replayed_counts.pending, 0);
        assert!(replayed_counts.caught_up);
    }

    /// The ledger cap fails OPEN: past the cap it clears rather than evicting
    /// selectively, so the worst case is the pre-fix leg (read everything every
    /// sweep) and never a silent permanent hold. Asserted at the LEG seam —
    /// a released id comes back in `to_read`, which is the thing that matters.
    #[test]
    fn the_verdict_ledger_cap_fails_open() {
        let _g = rea_verdict_exclusive();
        crate::services::rea_verdict_backoff::reset_for_test();
        // bounded-work: exactly REA_VERDICT_LEDGER_CAP iterations — the fill
        // loop that proves the cap, bounded by the constant it is asserting.
        for n in 0..crate::services::rea_verdict_backoff::REA_VERDICT_LEDGER_CAP {
            crate::services::rea_verdict_backoff::note_settled(
                &format!("heal-rea:cap:{n}"),
                "a|b|c|d",
                crate::metrics::ReaHealSkip::NoAdvance,
            );
        }
        crate::services::rea_verdict_backoff::note_settled(
            "heal-rea:cap:overflow",
            "a|b|c|d",
            crate::metrics::ReaHealSkip::NoAdvance,
        );
        assert!(
            crate::services::rea_verdict_backoff::tracked()
                <= crate::services::rea_verdict_backoff::REA_VERDICT_LEDGER_CAP,
            "the ledger must never grow past its cap"
        );
        let (to_read, _) = partition_rea_gap_ids(
            vec!["heal-rea:cap:0".to_string()],
            &std::collections::HashSet::new(),
            &evidence_map(&[("heal-rea:cap:0", "a|b|c|d")]),
            REA_W,
        );
        assert_eq!(
            to_read,
            vec!["heal-rea:cap:0".to_string()],
            "overflow must RELEASE ids back to read-every-sweep (fail-open), never strand them"
        );
        crate::services::rea_verdict_backoff::reset_for_test();
    }

    /// The sweep's commitment read must not stand in the lane a person is
    /// waiting in. Pinned as an inequality against the class the HTTP handler
    /// keeps, so flipping either constant to match the other fails HERE rather
    /// than silently re-merging the two lanes. Sibling of
    /// `head_adoption::tests::the_sweep_preflight_probe_is_background_classed`,
    /// which pins the same contract for the content arm's probe.
    #[test]
    fn the_rea_heal_commitment_read_is_background_classed() {
        use crate::conductor_admission::AdmissionClass;
        assert_eq!(REA_HEAL_PROBE_CLASS, AdmissionClass::Background);
        assert_ne!(
            REA_HEAL_PROBE_CLASS,
            AdmissionClass::Interactive,
            "a sweep read in the interactive lane is how a person's read gets starved — at \
             rest this one call was ~80% of the node's conductor traffic"
        );
        assert_eq!(
            crate::services::conductor_writes::REA_COMMITMENT_READ_DEFAULT_CLASS,
            AdmissionClass::Interactive,
            "the HTTP commitment read is a person waiting and must KEEP the interactive lane"
        );
        assert_ne!(
            REA_HEAL_PROBE_CLASS,
            crate::services::conductor_writes::REA_COMMITMENT_READ_DEFAULT_CLASS,
            "the reconciler's reads and a person's read must not draw on the same wait bound"
        );
    }

    /// Site 5 of the dead-anchor wedge (2026-10-07): the ghost-witness stamps
    /// `dead` only for ids whose absence the conductor answered THIS sweep. An
    /// id that reached the ghost set from the backoff REPLAY (a cached answer)
    /// may still be re-authored, but never re-killed on an answer nobody gave.
    #[test]
    fn ghost_witness_stamps_dead_only_from_a_fresh_answer() {
        let ghosts = vec![
            (
                "fresh-a".to_string(),
                "commons".to_string(),
                "concept".to_string(),
            ),
            (
                "cached-b".to_string(),
                "commons".to_string(),
                "concept".to_string(),
            ),
            (
                "fresh-c".to_string(),
                "commons".to_string(),
                "concept".to_string(),
            ),
        ];
        let replayed: std::collections::HashSet<String> =
            ["cached-b".to_string()].into_iter().collect();
        assert_eq!(
            fresh_ghost_ids(&ghosts, &replayed),
            vec!["fresh-a".to_string(), "fresh-c".to_string()]
        );
        // Nothing replayed: every ghost answered fresh, every ghost is stamped.
        assert_eq!(
            fresh_ghost_ids(&ghosts, &std::collections::HashSet::new()).len(),
            3
        );
        // Everything replayed: no death certificate is written this sweep.
        let all: std::collections::HashSet<String> =
            ghosts.iter().map(|(id, _, _)| id.clone()).collect();
        assert!(fresh_ghost_ids(&ghosts, &all).is_empty());
    }
}
