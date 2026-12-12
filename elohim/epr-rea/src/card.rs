//! The state of a unit of planned work, read as a fold over the ledger: one function every reader
//! calls, so a station in `epr flow context`, a backlog item and a column on a board all read the
//! same answer from the same records.
//!
//! A *card* is any `Intent` that work answers: a habit's station, a backlog item, a ledger row.
//! Its state is decided by the newest `Commitment` that satisfies it, by ledger order; every older
//! commitment is history (the station design's P2d ruling 1). One commitment reads:
//!
//! | State | When |
//! |---|---|
//! | `accepted` | the caller says it is accepted |
//! | `fulfilled` | the caller says an event that fulfils it is attributed to its pinned claimant |
//! | `discharged, unattributed` | some event fulfils it, by anyone else |
//! | `claimed` | it is `Active` and no event fulfils it |
//! | `open` | otherwise, or no commitment at all |
//!
//! Acceptance and attribution are judged by readers this crate does not hold (registered actors,
//! acceptance notes, the steward's covenant), so the caller supplies those two answers. Everything
//! else is read from the records alone: no clock, no filesystem, so two devices folding the same
//! ledger read the same state.

use cid::Cid;

use crate::model::CommitmentState;
use crate::store::FlowRecord;

/// What one card, or one commitment on it, reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CardState {
    Open,
    Claimed,
    DischargedUnattributed,
    Fulfilled,
    Accepted,
}

impl CardState {
    /// The words readers print, unchanged from the strings `epr flow` printed before this fold
    /// moved here.
    pub fn as_str(self) -> &'static str {
        match self {
            CardState::Open => "open",
            CardState::Claimed => "claimed",
            CardState::DischargedUnattributed => "discharged, unattributed",
            CardState::Fulfilled => "fulfilled",
            CardState::Accepted => "accepted",
        }
    }
}

impl std::fmt::Display for CardState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The two judgements the fold takes from its caller.
pub trait CardJudge {
    /// Whether this commitment is accepted.
    fn accepted(&self, commitment: &Cid) -> bool;
    /// Whether an event fulfilling this commitment is attributed to its own pinned claimant.
    fn attributed(&self, commitment: &Cid) -> bool;
}

/// A judge that accepts and attributes nothing: the state the records alone can show.
pub struct RecordsOnly;

impl CardJudge for RecordsOnly {
    fn accepted(&self, _: &Cid) -> bool {
        false
    }
    fn attributed(&self, _: &Cid) -> bool {
        false
    }
}

/// One commitment's own state.
pub fn commitment_state(
    records: &[(Cid, FlowRecord)],
    commitment: &Cid,
    judge: &(impl CardJudge + ?Sized),
) -> CardState {
    if judge.accepted(commitment) {
        return CardState::Accepted;
    }
    if judge.attributed(commitment) {
        return CardState::Fulfilled;
    }
    let discharged = records.iter().any(
        |(_, record)| matches!(record, FlowRecord::Event(e) if e.fulfills.contains(commitment)),
    );
    if discharged {
        return CardState::DischargedUnattributed;
    }
    let active = records.iter().any(|(id, record)| {
        matches!(record, FlowRecord::Commitment(k)
            if id == commitment && k.state == CommitmentState::Active)
    });
    if active {
        CardState::Claimed
    } else {
        CardState::Open
    }
}

/// Of `commitments`, the one the ledger holds latest. A commitment the ledger does not hold is
/// passed over.
pub fn newest<'a>(records: &[(Cid, FlowRecord)], commitments: &'a [Cid]) -> Option<&'a Cid> {
    commitments
        .iter()
        .filter_map(|c| Some((records.iter().position(|(id, _)| id == c)?, c)))
        .max_by_key(|(at, _)| *at)
        .map(|(_, c)| c)
}

/// A card's state, from the commitments that satisfy it: the newest decides, and with none it is
/// open.
pub fn card_state(
    records: &[(Cid, FlowRecord)],
    commitments: &[Cid],
    judge: &(impl CardJudge + ?Sized),
) -> CardState {
    newest(records, commitments).map_or(CardState::Open, |c| commitment_state(records, c, judge))
}

/// Every commitment in the ledger that satisfies any of `intents`, in ledger order.
pub fn satisfying(records: &[(Cid, FlowRecord)], intents: &[Cid]) -> Vec<Cid> {
    records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Commitment(c) if intents.iter().any(|i| c.satisfies.contains(i)) => {
                Some(*cid)
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{atom_cid, AgentRef, Commitment, FlowEvent, Intent, ResourceSpec};
    use crate::{Magnitude, ReaVerb};
    use std::collections::HashSet;

    fn intent(tag: &str) -> (Cid, FlowRecord) {
        let i = Intent {
            action: ReaVerb::Produce,
            resource_spec: ResourceSpec {
                classified_as: vec!["card-test".into(), tag.into()],
                quantity: None,
            },
            in_scope_of: atom_cid(&tag).unwrap(),
            raised_by: AgentRef("tool:test".into()),
        };
        (atom_cid(&i).unwrap(), FlowRecord::Intent(i))
    }

    fn commitment(intent: Cid, who: &str, state: CommitmentState) -> (Cid, FlowRecord) {
        let c = Commitment {
            action: ReaVerb::Produce,
            provider: AgentRef(who.into()),
            receiver: AgentRef("repo".into()),
            resource_spec: ResourceSpec {
                classified_as: vec![],
                quantity: None,
            },
            in_scope_of: intent,
            valid_from: None,
            valid_until: None,
            state,
            satisfies: vec![intent],
            bound: None,
        };
        (atom_cid(&c).unwrap(), FlowRecord::Commitment(c))
    }

    fn fulfils(commitment: Cid, who: &str) -> (Cid, FlowRecord) {
        let e = FlowEvent {
            action: ReaVerb::Produce,
            provider: AgentRef(who.into()),
            receiver: AgentRef("repo".into()),
            resource: commitment,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "card".into(),
            },
            process: None,
            in_scope_of: commitment,
            fulfills: vec![commitment],
            satisfies: vec![],
            occurred_at: "2026-12-12T00:00:00Z".into(),
            classified_as: vec![],
        };
        (atom_cid(&e).unwrap(), FlowRecord::Event(e))
    }

    struct Judge {
        accepted: HashSet<Cid>,
        attributed: HashSet<Cid>,
    }
    impl CardJudge for Judge {
        fn accepted(&self, c: &Cid) -> bool {
            self.accepted.contains(c)
        }
        fn attributed(&self, c: &Cid) -> bool {
            self.attributed.contains(c)
        }
    }

    #[test]
    fn no_commitment_is_open() {
        let (i, ir) = intent("a");
        let records = vec![(i, ir)];
        let cs = satisfying(&records, &[i]);
        assert!(cs.is_empty());
        assert_eq!(card_state(&records, &cs, &RecordsOnly), CardState::Open);
    }

    #[test]
    fn each_state_of_one_commitment() {
        let (i, ir) = intent("b");
        let (c, cr) = commitment(i, "agent:x", CommitmentState::Active);
        let mut records = vec![(i, ir), (c, cr)];
        assert_eq!(
            commitment_state(&records, &c, &RecordsOnly),
            CardState::Claimed
        );

        records.push(fulfils(c, "agent:y"));
        assert_eq!(
            commitment_state(&records, &c, &RecordsOnly),
            CardState::DischargedUnattributed
        );

        let mut judge = Judge {
            accepted: HashSet::new(),
            attributed: [c].into(),
        };
        assert_eq!(commitment_state(&records, &c, &judge), CardState::Fulfilled);
        judge.accepted.insert(c);
        assert_eq!(commitment_state(&records, &c, &judge), CardState::Accepted);
    }

    #[test]
    fn a_proposed_commitment_with_no_event_is_open() {
        let (i, ir) = intent("c");
        let (c, cr) = commitment(i, "agent:x", CommitmentState::Proposed);
        let records = vec![(i, ir), (c, cr)];
        assert_eq!(
            commitment_state(&records, &c, &RecordsOnly),
            CardState::Open
        );
    }

    #[test]
    fn the_newest_commitment_decides() {
        let (i, ir) = intent("d");
        let (old, oldr) = commitment(i, "agent:old", CommitmentState::Active);
        let (new, newr) = commitment(i, "agent:new", CommitmentState::Active);
        let records = vec![(i, ir), (old, oldr), fulfils(old, "agent:old"), (new, newr)];
        let cs = satisfying(&records, &[i]);
        assert_eq!(cs, vec![old, new]);
        assert_eq!(newest(&records, &cs), Some(&new));
        let judge = Judge {
            accepted: [old].into(),
            attributed: [old].into(),
        };
        // The older commitment is accepted, but the newer one decides.
        assert_eq!(card_state(&records, &cs, &judge), CardState::Claimed);
    }

    #[test]
    fn a_commitment_the_ledger_does_not_hold_is_passed_over() {
        let (i, ir) = intent("e");
        let (c, _) = commitment(i, "agent:x", CommitmentState::Active);
        let records = vec![(i, ir)];
        assert_eq!(newest(&records, &[c]), None);
        assert_eq!(card_state(&records, &[c], &RecordsOnly), CardState::Open);
    }

    #[test]
    fn words_are_the_words_readers_printed() {
        let words: Vec<_> = [
            CardState::Open,
            CardState::Claimed,
            CardState::DischargedUnattributed,
            CardState::Fulfilled,
            CardState::Accepted,
        ]
        .iter()
        .map(|s| s.as_str())
        .collect();
        assert_eq!(
            words,
            [
                "open",
                "claimed",
                "discharged, unattributed",
                "fulfilled",
                "accepted"
            ]
        );
    }
}
