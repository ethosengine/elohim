//! Pure folds over event history — resource STATE is derived, never stored
//! (P1: storage as reconciliation controller, applied to economics).

use std::collections::BTreeMap;

use cid::Cid;
use elohim_epr::algedonic::AlgedonicEvidence;
use elohim_epr::measure::{ClaimKind, Confidence, Interval, MeasureKind, Quantity, UnknownReason};
use elohim_epr::witness::{Magnitude, ReaVerb};

use crate::model::{Bound, Commitment, FlowEvent, Sense};

/// Derived state of one resource: per-(verb, unit) totals over its event history.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResourceState {
    pub event_count: u64,
    totals: BTreeMap<(String, String), f64>,
}

impl ResourceState {
    /// Total `Count` magnitude accumulated for `verb` in `unit` (0.0 if none).
    pub fn total(&self, verb: ReaVerb, unit: &str) -> f64 {
        self.totals
            .get(&(verb_key(&verb), unit.to_string()))
            .copied()
            .unwrap_or(0.0)
    }
}

fn verb_key(verb: &ReaVerb) -> String {
    format!("{verb:?}")
}

/// Fold the events touching `resource` into its derived state.
pub fn resource_state(resource: &Cid, events: &[FlowEvent]) -> ResourceState {
    let mut state = ResourceState::default();
    for event in events.iter().filter(|e| &e.resource == resource) {
        state.event_count += 1;
        if let Magnitude::Count { value, unit } = &event.quantity {
            *state
                .totals
                .entry((verb_key(&event.action), unit.clone()))
                .or_insert(0.0) += value;
        }
    }
    state
}

/// Borrowed input to the fold. The caller must verify provenance and standing.
/// The operation identifies a request or interval across transport retries.
/// For custody, the two checks bracket [started_at, event.occurred_at).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServiceReceipt<'a> {
    pub operation: Cid,
    pub event: &'a FlowEvent,
    pub started_at: Option<&'a str>,
}

impl<'a> ServiceReceipt<'a> {
    pub fn delivery(operation: Cid, event: &'a FlowEvent) -> Self {
        Self {
            operation,
            event,
            started_at: None,
        }
    }
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum MeterError {
    #[error("invalid service commitment")]
    InvalidCommitment,
    #[error("service operation {operation}: {cause}")]
    Receipt { operation: Cid, cause: MeterFault },
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum MeterFault {
    #[error("conflicting replay")]
    Conflict,
    #[error("invalid fulfillment edge or action")]
    InvalidService,
    #[error("external or malformed observation")]
    External,
    #[error("wrong unit or invalid amount")]
    Quantity,
    #[error("invalid timestamp")]
    Timestamp,
    #[error("check outside the grant")]
    OutsideGrant,
    #[error("unexpected, missing or empty custody interval")]
    Interval,
    #[error("overlapping custody intervals")]
    Overlap,
}

/// An operation belongs to its verified provider. Another provider cannot
/// invalidate it by copying its ID. For any operation touching this promise,
/// compare all of that provider's supplied receipts, even across grants.
/// The caller must check grant history for receipts outside this input and
/// verify the amount (payload size times duration for byte-seconds).
pub fn metered_service<'a>(
    promise: &Commitment,
    resource: &Cid,
    receipts: impl IntoIterator<Item = ServiceReceipt<'a>>,
) -> Result<FulfillmentStatus, MeterError> {
    use MeterError::InvalidCommitment;
    let cid = crate::atom_cid(promise).map_err(|_| InvalidCommitment)?;
    let Some(Magnitude::Count { unit, value }) = &promise.resource_spec.quantity else {
        return Err(InvalidCommitment);
    };
    if promise.state != crate::CommitmentState::Active
        || promise.action != ReaVerb::DeliverService
        || promise.provider.0.starts_with("service:")
        || unit.is_empty()
        || !value.is_finite()
        || *value < 0.0
    {
        return Err(InvalidCommitment);
    }
    let instant = chrono::DateTime::parse_from_rfc3339;
    let parse = |date: &Option<String>| {
        date.as_deref()
            .map(instant)
            .transpose()
            .map_err(|_| InvalidCommitment)
    };
    let start = parse(&promise.valid_from)?;
    let end = parse(&promise.valid_until)?;
    if start.zip(end).is_some_and(|(a, b)| a >= b) {
        return Err(InvalidCommitment);
    }
    let eligible = |at| start.is_none_or(|a| at >= a) && end.is_none_or(|b| at < b);
    let mut operations: BTreeMap<Cid, (ServiceReceipt<'_>, bool, bool)> = BTreeMap::new();
    for receipt in receipts {
        let e = receipt.event;
        if e.provider != promise.provider {
            continue;
        }
        let matches = e.fulfills.contains(&cid)
            && e.receiver == promise.receiver
            && e.in_scope_of == promise.in_scope_of
            && e.resource == *resource;
        operations
            .entry(receipt.operation)
            .and_modify(|(first, selected, conflict)| {
                *selected |= matches;
                *conflict |= *first != receipt;
            })
            .or_insert((receipt, matches, false));
    }
    let mut intervals = Vec::new();
    let mut events = Vec::new();
    let mut sum = 0.;
    for (operation, (receipt, selected, conflict)) in operations {
        if !selected {
            continue;
        }
        let reject = |cause| MeterError::Receipt { operation, cause };
        if conflict {
            return Err(reject(MeterFault::Conflict));
        }
        let e = receipt.event;
        if e.fulfills != [cid] || e.action != promise.action {
            return Err(reject(MeterFault::InvalidService));
        }
        if !matches!(
            crate::external::ExternalClaim::read(&e.classified_as),
            Ok(None)
        ) {
            return Err(reject(MeterFault::External));
        }
        let amount =
            count_in_unit(&e.quantity, unit).ok_or_else(|| reject(MeterFault::Quantity))?;
        sum += amount;
        if amount < 0. || !sum.is_finite() {
            return Err(reject(MeterFault::Quantity));
        }
        let until = instant(&e.occurred_at).map_err(|_| reject(MeterFault::Timestamp))?;
        if !eligible(until) {
            return Err(reject(MeterFault::OutsideGrant));
        }
        if let Some(raw) = receipt.started_at {
            if unit != "byte-seconds" {
                return Err(reject(MeterFault::Interval));
            }
            let from = instant(raw).map_err(|_| reject(MeterFault::Timestamp))?;
            if !eligible(from) {
                return Err(reject(MeterFault::OutsideGrant));
            }
            if from >= until {
                return Err(reject(MeterFault::Interval));
            }
            intervals.push((from, until, operation));
        } else if unit == "byte-seconds" {
            return Err(reject(MeterFault::Interval));
        }
        events.push(e.clone());
    }
    intervals.sort_unstable();
    for pair in intervals.windows(2) {
        if pair[1].0 < pair[0].1 {
            return Err(MeterError::Receipt {
                operation: pair[1].2,
                cause: MeterFault::Overlap,
            });
        }
    }
    Ok(fulfillment(&cid, promise, &events))
}

/// Plan-vs-actual for one commitment: which events discharge it, how far along — and whether
/// the stock flowing against it has crossed a bound the promise declared.
#[derive(Debug, Clone, PartialEq)]
pub struct FulfillmentStatus {
    pub commitment: Cid,
    pub event_count: u64,
    pub fulfilled_quantity: f64,
    pub expected_quantity: Option<f64>,
    /// Derived algedonic pain against [`Commitment::bound`]. `Some` only when the promise
    /// declared a ceiling AND the folded stock has reached one of its lines; `None` covers
    /// both honest silences — an unbounded promise, and a stock still inside the band.
    ///
    /// Like every other field here it is DERIVED, never stored: two peers folding the same
    /// events mint the same evidence.
    pub pain: Option<AlgedonicEvidence>,
}

impl FulfillmentStatus {
    /// fulfilled/expected in the commitment's declared unit; None when unbounded.
    pub fn ratio(&self) -> Option<f64> {
        match self.expected_quantity {
            Some(expected) if expected > 0.0 => Some(self.fulfilled_quantity / expected),
            _ => None,
        }
    }
}

/// The crate's SINGLE algedonic-evidence constructor: a bound plus the stock folded against it
/// yields exactly one evidence shape, or silence.
///
/// Because every `AlgedonicEvidence` minted here is chosen from the crossing rather than
/// assembled field-by-field, the extra-evidence-key edge — a `threshold_pct` riding on breach
/// evidence, which the wire coherence check in `elohim_epr::algedonic` refuses — stays
/// theoretical on this path. `bound_ref` is the bounding commitment's CID and nothing else.
///
/// Public because [`fulfillment`] is not the only way a level against a promise's bound gets
/// measured: a reader that folds the level some other way (a stock over a scope, a projected
/// count) judges it here rather than re-implementing the crossing — and inherits the floor
/// withholding below instead of inventing its own floor semantics.
pub fn level_evidence(
    commitment_cid: &Cid,
    bound: &Bound,
    stock: f64,
) -> Option<AlgedonicEvidence> {
    // A FLOOR bound mints no evidence yet, and that silence is deliberate.
    // `elohim_epr::algedonic::AlgedonicEvidence` is ceiling-signed IN THE TYPE: its `crossed()`
    // is `stock >= band_edge`, so a floor breach emitted through it would produce a signal whose
    // own `crossed()` reads FALSE — pain that denies itself, which is worse than no pain at all.
    // That reason stands on its own and is the whole reason for the withholding.
    //
    // CORRECTION 2026-08-12 (re-measured; the earlier comment here asserted two blockers that do
    // not exist, and the correction INVERTS the cost of fixing this):
    //   * The evidence object is NOT schema-pinned. `additionalProperties` is `false` on the
    //     signal ENVELOPE but **`true` on `properties.evidence`** in both
    //     `algedonic-{approach,breach}.schema.json`. A `sense` discriminator is already
    //     admissible on the wire.
    //   * There is no whitelist to move. `SIGNAL_KINDS` in
    //     `content_store_integrity/src/feedback_signal.rs` is
    //     `[squelch, correction, retraction, quarantine, vouch, forget-request]` — it holds no
    //     algedonic kind, and NO file under `elohim/holochain/` mentions algedonic at all. The
    //     DHT extension described in `elohim_epr::algedonic`'s wire-contract section is the
    //     intended path, not a shipped one.
    //
    // So this is not a costly wire migration gated behind a design pass; it is a type change in
    // this family. The permissiveness is a HAZARD rather than an affordance: a floor payload
    // would validate green against both schemas TODAY and be read as a ceiling by any consumer
    // calling `crossed()` — silent acceptance, the C4 shape. The withholding is what keeps that
    // unreachable, so it stays until `AlgedonicEvidence` carries `Sense` in the type.
    //
    // Honest absence, not a zero: a floor bound is declarable and measurable today, and only its
    // *signal* is withheld. See `a_floor_bound_withholds_evidence_rather_than_inverting_it`.
    if bound.sense() == Sense::Floor {
        return None;
    }
    let bound_ref = commitment_cid.to_string();
    if bound.breached_by(stock) {
        Some(AlgedonicEvidence::Breach {
            stock,
            limit: bound.limit,
            bound_ref,
        })
    } else if bound.approached_by(stock) {
        Some(AlgedonicEvidence::Approach {
            stock,
            limit: bound.limit,
            bound_ref,
            threshold_pct: bound.threshold_pct,
        })
    } else {
        None
    }
}

/// Fold `events` against one commitment (identified by `commitment_cid`).
/// Only events whose `fulfills` names the commitment count; quantity sums `Count`
/// magnitudes matching the commitment's declared unit.
///
/// The same event filter carries the bound: `fulfills` is the edge the DHT spells
/// `bounded_by`, so the flows that discharge a promise ARE the flows that accumulate against
/// its ceiling — summed in the bound's own unit, which need not be the expected quantity's.
pub fn fulfillment(
    commitment_cid: &Cid,
    commitment: &Commitment,
    events: &[FlowEvent],
) -> FulfillmentStatus {
    let expected = commitment
        .resource_spec
        .quantity
        .as_ref()
        .and_then(|m| match m {
            Magnitude::Count { value, unit } => Some((unit.clone(), *value)),
            _ => None,
        });

    let mut event_count = 0;
    let mut fulfilled_quantity = 0.0;
    let mut bound_stock = 0.0;
    for event in events
        .iter()
        .filter(|e| e.fulfills.contains(commitment_cid))
    {
        event_count += 1;
        if let Some((unit, _)) = &expected {
            if let Some(value) = count_in_unit(&event.quantity, unit) {
                fulfilled_quantity += value;
            }
        }
        if let Some(bound) = &commitment.bound {
            if let Some(value) = count_in_unit(&event.quantity, &bound.unit) {
                bound_stock += value;
            }
        }
    }

    FulfillmentStatus {
        commitment: *commitment_cid,
        event_count,
        fulfilled_quantity,
        expected_quantity: expected.map(|(_, value)| value),
        pain: commitment
            .bound
            .as_ref()
            .and_then(|bound| level_evidence(commitment_cid, bound, bound_stock)),
    }
}

/// Helper: the `Count` value of a magnitude when its unit matches, else None.
pub(crate) fn count_in_unit(magnitude: &Magnitude, unit: &str) -> Option<f64> {
    match magnitude {
        Magnitude::Count { value, unit: u } if u == unit => Some(*value),
        _ => None,
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum FoldError {
    #[error("cannot fold mixed measure kinds: {0:?} and {1:?}")]
    MixedKinds(MeasureKind, MeasureKind),
    #[error("cannot fold an empty set")]
    Empty,
}

/// Rank claim kinds weakest-last so a fold can take the minimum honestly — [`ClaimKind::rank`],
/// the one definition every claim reduction shares.
fn claim_rank(c: ClaimKind) -> u8 {
    c.rank()
}

/// The closure law (L5): a fold over interval-carrying quantities RETURNS an
/// interval, and never claims to be better-known than its worst input.
///
/// Slice-1 interval arithmetic is deliberately naive — `[a,b]+[c,d]=[a+c,b+d]`
/// assumes perfect correlation and therefore OVER-widens for independent terms.
/// Over-widening never manufactures precision; a correlation-aware fold is
/// slice-2 work (spec open question Q1).
///
/// Determinism here is narrower than "commutative, therefore order-independent
/// by construction": `f64` addition is commutative but NOT associative, so a
/// multi-term sum is order-dependent in general. The reordering regression
/// test below passes because its fixture bounds are exactly representable in
/// binary floating point, not because summation order is provably irrelevant.
/// The weakest-claim reduction IS a genuine order-independent min — `claim_rank`
/// has no associativity concern, AND it is injective over the five kinds, so no
/// two distinct claims can tie and be resolved by position. The unknown-reason
/// reduction beside it needs a second ingredient to earn the same sentence:
/// `tightenable()` maps seven reasons onto three responses, so distinct reasons
/// DO tie, and `max_by_key`'s last-maximum rule would resolve those ties by
/// input order — two peers folding the same multiset in different orders would
/// mint `Quantity` values that are not equal. `UnknownReason::reduce` breaks the
/// tie on `stable_index`, a total order, which restores the property.
/// Cross-peer determinism at a band edge, where
/// two peers could fold the same terms in different orders and land on
/// different rounding, is explicitly out of scope for slice 1 and is named as
/// slice-2 work. Do not "fix" this with a canonicalizing sort here — sort order
/// is a slice-2 decision (event id? timestamp? CID?) this fold does not make.
pub fn with_uncertainty(items: &[Quantity]) -> Result<Quantity, FoldError> {
    let first = items.first().ok_or(FoldError::Empty)?;
    let kind = first.kind;
    for q in items {
        if q.kind != kind {
            return Err(FoldError::MixedKinds(kind, q.kind));
        }
    }
    let value = items.iter().map(|q| q.value).sum();
    let lo = items.iter().map(|q| q.confidence.interval.lo).sum();
    let hi = items.iter().map(|q| q.confidence.interval.hi).sum();
    let weakest = items
        .iter()
        .max_by_key(|q| claim_rank(q.confidence.claim))
        .map(|q| q.confidence.claim)
        .unwrap_or(ClaimKind::Imputed);
    let folded = Interval::new(lo, hi);
    // The same reduction the weakest-claim line performs, applied to the reason: among the
    // contributors that are themselves unknown, carry the LEAST tightenable one. An aggregate is
    // no more improvable than its worst term, so if one contributor is `Incommensurable`, the
    // aggregate is too — and a work-queue that inherited only "unknown" would happily rank
    // "measure this harder" against a number no measurement can ever touch.
    //
    // Only attached when the fold itself came back unknown, which preserves the field's
    // invariant. Note the converse does not hold and is not claimed: two bounded-on-one-side
    // terms ([-inf,5] and [3,+inf]) sum to an unknown with no contributing reason, and `None`
    // there is the honest answer rather than a guess.
    //
    // `UnknownReason::reduce` and not a local `max_by_key` on `tightenable()`: that classifier is
    // non-injective (seven reasons, three responses), and `max_by_key` keeps the LAST maximum, so
    // keying on it alone makes an equal-rank pair resolve by INPUT ORDER — the reordering
    // regression below would still pass while `Quantity` equality across peers quietly broke.
    // `reduce` breaks the tie on a total order. See the note on determinism above.
    let unknown_reason = if folded.is_unknown() {
        UnknownReason::reduce(
            items
                .iter()
                .filter(|q| q.confidence.interval.is_unknown())
                .filter_map(|q| q.confidence.unknown_reason),
        )
    } else {
        None
    };
    Ok(Quantity {
        value,
        kind,
        confidence: Confidence {
            claim: weakest,
            interval: folded,
            basis: format!("fold of {} terms", items.len()),
            unknown_reason,
        },
    })
}
