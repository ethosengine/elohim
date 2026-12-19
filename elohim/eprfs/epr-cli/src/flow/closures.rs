//! One closure rule over the flow plane: which `run:correction` records a later note discharged.
//!
//! Lifted out of `concerns::corrections` (placement design §2.1) so the corrections ledger and the
//! context read answer "is this correction closed?" with one rule instead of two. The rule is
//! identity, never date: a correction is closed when a LATER note of a closing kind, under the SAME
//! subject label, carries `closes:<its exact CID>`. The label, not the resource CID, because a
//! repair changes the bytes the correction pinned.

use std::collections::BTreeMap;

use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord, Magnitude};
use serde::Serialize;

use super::note::{CLOSES_SLOT_PREFIX, NOTE_UNIT, REASON_SLOT_PREFIX};

/// The kinds of note that may discharge a correction.
///
/// `run:failed-approach` is deliberately absent: an approach that did not work closes nothing, and
/// admitting it would let "we tried and stopped" read as "resolved" — the same inference, one layer
/// down, that the date heuristic made at the filename level.
const CLOSURE_KINDS: [&str; 4] = [
    "run:observation",
    "run:ruling",
    "run:verdict",
    "run:correction",
];

/// One open-able `run:correction` record, as the ledger holds it.
#[derive(Debug, Clone)]
pub struct CorrectionRecord {
    /// The record's atom CID — the identity a closure must name.
    pub cid: String,
    /// The subject label the note was written against (`classified_as[1]`).
    pub target: String,
    /// The resource the note refers to.
    pub resource: String,
    pub occurred_at: String,
    pub reason: String,
    /// The record's position in the snapshot, for the later-than check.
    pub index: usize,
}

/// One closure act, named by the note that made it.
#[derive(Debug, Serialize)]
pub struct Closure {
    pub correction_cid: String,
    /// The CID of the note that carried `closes:`.
    pub closed_by: String,
    pub kind: String,
    pub occurred_at: String,
    pub reason: String,
}

/// Every correction in one snapshot and the closures that discharge them.
#[derive(Debug, Default)]
pub struct ClosureIndex {
    /// Every run:correction that carries no `closes:`, first occurrence per CID, in record order.
    pub corrections: Vec<CorrectionRecord>,
    /// Closures keyed by the correction CID each discharges (the map `Corrections.resolved`
    /// serializes).
    pub resolved: BTreeMap<String, Vec<Closure>>,
    /// Correction-scan issues first, then closure-scan issues, each in record order.
    pub issues: Vec<String>,
}

impl ClosureIndex {
    /// Whether a later note under the same label names this correction in `closes:`.
    pub fn is_closed(&self, cid: &Cid) -> bool {
        self.resolved.contains_key(&cid.to_string())
    }

    /// The corrections no closure discharges, in record order.
    pub fn open(&self) -> impl Iterator<Item = &CorrectionRecord> {
        self.corrections
            .iter()
            .filter(|row| !self.resolved.contains_key(&row.cid))
    }
}

/// Build the index over one snapshot of records.
pub fn index(records: &[(Cid, FlowRecord)]) -> ClosureIndex {
    let mut issues = Vec::new();
    let mut corrections: Vec<CorrectionRecord> = Vec::new();
    let mut positions: BTreeMap<String, usize> = BTreeMap::new();
    for (index, (cid, record)) in records.iter().enumerate() {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        if !is_note(event)
            || event.classified_as.first().map(String::as_str) != Some("run:correction")
        {
            continue;
        }
        // A correction that CARRIES `closes:` is a closure act, not an open concern of its own.
        // Without this, every closure written as `--kind correction` would arrive as a fresh
        // unresolved correction needing its own closure — a treadmill where the list can never
        // reach zero however much work is actually discharged.
        if event
            .classified_as
            .iter()
            .any(|slot| slot.starts_with(CLOSES_SLOT_PREFIX))
        {
            continue;
        }
        let Some(target) = event.classified_as.get(1) else {
            issues.push(format!(
                "ledger record {index}: correction names no target slot"
            ));
            continue;
        };
        let Some(reason) = slot(event, REASON_SLOT_PREFIX) else {
            issues.push(format!(
                "ledger record {index}: correction carries no authored reason"
            ));
            continue;
        };
        let cid = cid.to_string();
        if positions.contains_key(&cid) {
            // Identity is the atom CID, so a repeated one is the SAME record, never a second event.
            continue;
        }
        positions.insert(cid.clone(), index);
        corrections.push(CorrectionRecord {
            cid,
            target: target.clone(),
            resource: event.resource.to_string(),
            occurred_at: event.occurred_at.clone(),
            reason,
            index,
        });
    }

    let by_cid: BTreeMap<&str, &CorrectionRecord> = corrections
        .iter()
        .map(|row| (row.cid.as_str(), row))
        .collect();
    let mut resolved: BTreeMap<String, Vec<Closure>> = BTreeMap::new();
    for (index, (cid, record)) in records.iter().enumerate() {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        if !is_note(event) {
            continue;
        }
        let Some(kind) = event.classified_as.first() else {
            continue;
        };
        if !CLOSURE_KINDS.contains(&kind.as_str()) {
            continue;
        }
        let Some(closed) = slot(event, CLOSES_SLOT_PREFIX) else {
            continue;
        };
        let Some(correction) = by_cid.get(closed.as_str()) else {
            issues.push(format!(
                "ledger record {index}: closure names unknown correction {closed}"
            ));
            continue;
        };
        // Identity is matched on the SUBJECT LABEL, not on the resource CID.
        //
        // This is the one place the distinction is load-bearing. A correction pins the bytes it was
        // written against; a repair CHANGES those bytes, so the closure's resource CID is expected
        // to differ. Requiring resource equality would make every genuine repair unable to close
        // the correction it repaired, while leaving only no-op closures admissible. The exact
        // correction is already named by `closes:<cid>`; the label check is what stops a closure
        // for one surface being read as a closure on another.
        if event.classified_as.get(1).map(String::as_str) != Some(correction.target.as_str()) {
            issues.push(format!(
                "ledger record {index}: closure for {closed} names a different subject"
            ));
            continue;
        }
        if positions.get(&closed).is_some_and(|at| index <= *at) {
            issues.push(format!(
                "ledger record {index}: closure for {closed} is not later than the correction"
            ));
            continue;
        }
        resolved.entry(closed).or_default().push(Closure {
            correction_cid: correction.cid.clone(),
            closed_by: cid.to_string(),
            kind: kind.clone(),
            occurred_at: event.occurred_at.clone(),
            reason: slot(event, REASON_SLOT_PREFIX).unwrap_or_default(),
        });
    }

    ClosureIndex {
        corrections,
        resolved,
        issues,
    }
}

/// The ledger's own note test: the note unit, whatever the verb. Kept exactly as
/// `concerns::corrections` held it, so the corrections ledger reads the records it always read.
fn is_note(event: &FlowEvent) -> bool {
    matches!(&event.quantity, Magnitude::Count { unit, .. } if unit == NOTE_UNIT)
}

fn slot(event: &FlowEvent, prefix: &str) -> Option<String> {
    event
        .classified_as
        .iter()
        .find_map(|value| value.strip_prefix(prefix).map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;
    use elohim_epr_rea::{atom_cid, AgentRef, ReaVerb};

    fn cid_of(seed: &str) -> Cid {
        atom_cid(&seed.to_string()).expect("cid")
    }

    fn note(slots: &[&str], occurred_at: &str) -> FlowRecord {
        FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("agent:reviewer@opus-5".to_string()),
            receiver: AgentRef("repo:ethosengine/elohim".to_string()),
            resource: cid_of("bytes"),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: NOTE_UNIT.to_string(),
            },
            process: None,
            in_scope_of: cid_of("scope"),
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            classified_as: slots.iter().map(|s| s.to_string()).collect(),
            occurred_at: occurred_at.to_string(),
        })
    }

    #[test]
    fn a_closure_for_a_different_subject_closes_nothing() {
        let correction = cid_of("correction");
        let closes = format!("closes:{correction}");
        let records = vec![
            (
                correction,
                note(
                    &["run:correction", "docs/a.md", "reason:STALE: wrong"],
                    "2026-09-01T00:00:00Z",
                ),
            ),
            (
                cid_of("elsewhere"),
                note(
                    &["run:observation", "docs/b.md", "reason:repaired", &closes],
                    "2026-09-02T00:00:00Z",
                ),
            ),
        ];
        let index = index(&records);
        assert!(
            !index.is_closed(&correction),
            "a different label closes nothing"
        );
        assert_eq!(index.open().count(), 1);
        assert_eq!(
            index.issues,
            vec![format!(
                "ledger record 1: closure for {correction} names a different subject"
            )]
        );

        let mut same_label = records;
        same_label.push((
            cid_of("here"),
            note(
                &["run:observation", "docs/a.md", "reason:repaired", &closes],
                "2026-09-03T00:00:00Z",
            ),
        ));
        let index = super::index(&same_label);
        assert!(index.is_closed(&correction), "the same label closes it");
        assert_eq!(index.open().count(), 0);
    }
}
