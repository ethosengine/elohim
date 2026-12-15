//! The periodic drift check: the pure half.
//!
//! While a bounded child runs, the supervisor's watch looks at its leaf on a fixed tick and
//! reports what it saw as a [`LeafObservation`]. Every decision about that observation is made
//! here:
//!
//! - [`judge_drift`]: which ways the leaf drifted from what held at start ([`Drift`] kinds). A leaf
//!   that no longer exists is only [`Drift::LeafGone`]; a membership that could not be read is
//!   never [`Drift::LeftLeaf`]; a look that could not be read ([`Presence::Unknown`]) judges
//!   nothing.
//! - [`answer_drift`]: what each drift asks for. A knob changed in a leaf that still exists is
//!   re-applied; a leaf that is gone, or a child seen outside it, lowers every resource the leaf
//!   held.
//! - [`lower_for`] and [`lower_each`]: the enforcement after a loss, each lost resource with the
//!   reason that lowered it, recomputed with [`decide_tier`]. It never raises a tier.
//! - [`deciding_cause`]: the one reason a lowering (and a withdrawal) records: the loss that took
//!   the tier below the requirement, losses taken in the record's order.
//! - [`must_stop`]: whether a child that required a tier no longer meets it, and so is stopped.
//!
//! Nothing here performs I/O or names a path: the records these decisions change (the passport's
//! [`Enforcement`], the witness's drift kinds) are serialized and content-addressed.

use crate::{
    enforce::{
        decide_tier, meets, tier_rank, Applied, BoundResource, CgroupKnob, Drift, Enforcement,
        KnobWrite, NoLeaf, NotApplied,
    },
    passport::EffectiveTier,
};

/// Where the child was seen, relative to its own leaf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Membership {
    /// In its leaf, or in a cgroup below it.
    InLeaf,
    /// Somewhere other than its leaf.
    Elsewhere,
    /// Not read (the membership was unreadable, or ark does not know its own cgroup's path).
    /// Never taken as having left.
    Unknown,
}

/// Whether a running child's leaf was seen to exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// The leaf was read.
    Exists,
    /// The leaf does not exist: its read failed with "not found", and nothing else.
    Gone,
    /// The leaf could not be read for another reason (too many open files, out of memory, an
    /// interrupted call): nothing is known of it, and nothing is judged from this look.
    Unknown,
}

/// What one look at a running child's leaf saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeafObservation {
    /// Whether the leaf exists, does not, or could not be told.
    pub presence: Presence,
    /// Each knob read, with its text; `None` when it could not be read.
    pub knobs: Vec<(CgroupKnob, Option<String>)>,
    /// Where the child was.
    pub member: Membership,
}

/// The ways a leaf drifted from the writes that held at start (`held`), as `seen`.
///
/// A look that could not be read ([`Presence::Unknown`]) is no drift at all: only a leaf that does
/// not exist is gone, and an unknown look lowers nothing. A leaf that is gone is
/// [`Drift::LeafGone`] alone: its knobs cannot be read and the child cannot be in it. Otherwise every held write whose knob reads differently, or could not be read, or
/// was not read, is [`Drift::KnobChanged`], and a child seen elsewhere is [`Drift::LeftLeaf`]. An
/// unknown membership is no drift.
pub fn judge_drift(held: &[KnobWrite], seen: &LeafObservation) -> Vec<Drift> {
    match seen.presence {
        Presence::Unknown => return Vec::new(),
        Presence::Gone => return vec![Drift::LeafGone],
        Presence::Exists => {}
    }
    let mut out = Vec::new();
    for write in held {
        let read = seen
            .knobs
            .iter()
            .find(|(knob, _)| *knob == write.knob)
            .and_then(|(_, text)| text.as_deref());
        if !read.is_some_and(|text| crate::enforce::read_back_matches(write, text)) {
            out.push(Drift::KnobChanged { knob: write.knob });
        }
    }
    if seen.member == Membership::Elsewhere {
        out.push(Drift::LeftLeaf);
    }
    out
}

/// What one drift asks of the watch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DriftAnswer {
    /// Write the knob again, as it was written at start, and read it back.
    Reapply(KnobWrite),
    /// The leaf holds nothing for this child any more: every resource it held is lowered, for this
    /// reason.
    LowerAll(NoLeaf),
}

/// What a drift asks for: a knob changed in an existing leaf is re-applied (from `held`, the
/// write as made at start); a gone leaf or a child seen outside it lowers everything the leaf
/// held. `None` for a drift nothing answers while the child runs ([`Drift::PeakOverBound`], which
/// is judged at settle), or a changed knob that was never held.
pub fn answer_drift(drift: &Drift, held: &[KnobWrite]) -> Option<DriftAnswer> {
    match drift {
        Drift::KnobChanged { knob } => held
            .iter()
            .find(|write| write.knob == *knob)
            .cloned()
            .map(DriftAnswer::Reapply),
        Drift::LeafGone => Some(DriftAnswer::LowerAll(NoLeaf::LeafGone)),
        Drift::LeftLeaf => Some(DriftAnswer::LowerAll(NoLeaf::LeftLeaf)),
        Drift::PeakOverBound => None,
    }
}

/// The resources an enforcement holds in the child's own leaf.
pub fn leaf_held(enforcement: &Enforcement) -> Vec<BoundResource> {
    enforcement
        .resources
        .iter()
        .filter(|resource| resource.applied == Applied::Leaf)
        .map(|resource| resource.resource)
        .collect()
}

/// The enforcement after the leaf stopped holding `lost` while the child ran, for `why`.
///
/// Each lost resource held in the leaf becomes [`NotApplied::LostWhileRunning`] (tier None) with
/// `why` as its leaf reason; nothing else is put in its place, because no rlimit or nice can be
/// applied to a process after it started. When the leaf itself is gone or the child left it, the
/// record says the child is in no leaf of its own. The tier is recomputed with [`decide_tier`]
/// and is never above the tier it had: lowering never raises.
pub fn lower_for(enforcement: &Enforcement, lost: &[BoundResource], why: NoLeaf) -> Enforcement {
    let each: Vec<(BoundResource, NoLeaf)> = lost.iter().map(|resource| (*resource, why)).collect();
    let mut out = lower_each(enforcement, &each);
    if matches!(why, NoLeaf::LeafGone | NoLeaf::LeftLeaf) {
        out.leaf = false;
        out.no_leaf = Some(why);
    }
    out
}

/// [`lower_for`] where each lost resource carries its own reason: a resource lowered in one look
/// records the reason that lowered it, never another resource's. A contested knob's resource
/// becomes [`NotApplied::Contested`], any other loss [`NotApplied::LostWhileRunning`]. When any
/// reason is that the leaf is gone or the child left it, the record says the child is in no leaf
/// of its own, for the first such reason in the record's order. The tier never rises.
pub fn lower_each(enforcement: &Enforcement, lost: &[(BoundResource, NoLeaf)]) -> Enforcement {
    let mut out = enforcement.clone();
    let reason = |resource: BoundResource| {
        lost.iter()
            .find(|(lost, _)| *lost == resource)
            .map(|(_, why)| *why)
    };
    for resource in &mut out.resources {
        let Some(why) = reason(resource.resource) else {
            continue;
        };
        if resource.applied != Applied::Leaf {
            continue;
        }
        // A contested knob is its own fact: the knob held whenever ark looked, but not between.
        let not_applied = if matches!(why, NoLeaf::KnobContested { .. }) {
            NotApplied::Contested
        } else {
            NotApplied::LostWhileRunning
        };
        resource.applied = Applied::NotApplied { why: not_applied };
        resource.leaf_refused = Some(why);
        resource.notes.clear();
        resource.cpu_weight = None;
        if matches!(why, NoLeaf::LeafGone | NoLeaf::LeftLeaf) && out.no_leaf.is_none() {
            out.leaf = false;
            out.no_leaf = Some(why);
        }
    }
    let recomputed = decide_tier(&out.resources);
    out.tier = lower_of(&enforcement.tier, &recomputed);
    out
}

/// The one reason a lowering records (and a withdrawal's `why`): the losses are taken one at a
/// time in the order the record lists its resources, and the reason is that of the first loss
/// after which the tier no longer meets `required`. When two would qualify, the resource the
/// record lists first is chosen. With nothing required, or when no single step crosses the
/// requirement, it is the first lost resource in the record's order. `None` when nothing that the
/// leaf held was lost.
pub fn deciding_cause(
    before: &Enforcement,
    lost: &[(BoundResource, NoLeaf)],
    required: Option<&EffectiveTier>,
) -> Option<NoLeaf> {
    let in_order: Vec<(BoundResource, NoLeaf)> = before
        .resources
        .iter()
        .filter(|resource| resource.applied == Applied::Leaf)
        .filter_map(|resource| {
            lost.iter()
                .find(|(lost, _)| *lost == resource.resource)
                .copied()
        })
        .collect();
    let first = in_order.first().map(|(_, why)| *why);
    let Some(required) = required else {
        return first;
    };
    let mut now = before.clone();
    for step in &in_order {
        now = lower_each(&now, std::slice::from_ref(step));
        if !meets(&now.tier, required) {
            return Some(step.1);
        }
    }
    first
}

/// The lower of two achieved tiers (an unknown tier ranks with None).
fn lower_of(a: &EffectiveTier, b: &EffectiveTier) -> EffectiveTier {
    if tier_rank(b) < tier_rank(a) {
        b.clone()
    } else {
        a.clone()
    }
}

/// How many consecutive looks may each find the same knob changed and put it back before the
/// resource it holds is lowered as contested ([`NoLeaf::KnobContested`]). A look that finds the
/// knob as written ends the run.
pub const CONTESTED_TICKS: u32 = 5;

/// Whether a run of `consecutive` put-backs of one knob makes it contested.
pub fn is_contested(consecutive: u32) -> bool {
    consecutive >= CONTESTED_TICKS
}

/// Whether a running child must be stopped: it required a tier, and what it now holds does not
/// meet it ([`meets`]: a required tier this build does not know is never met).
pub fn must_stop(enforcement: &Enforcement, require: Option<&EffectiveTier>) -> bool {
    require.is_some_and(|required| !meets(&enforcement.tier, required))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enforce::{Confinement, ResourceEnforcement};

    fn write(knob: CgroupKnob, value: &str) -> KnobWrite {
        KnobWrite {
            knob,
            value: value.to_string(),
        }
    }

    fn held() -> Vec<KnobWrite> {
        vec![
            write(CgroupKnob::MemoryHigh, "32505856"),
            write(CgroupKnob::MemoryMax, "33554432"),
            write(CgroupKnob::PidsMax, "16"),
        ]
    }

    fn seen(knobs: &[(CgroupKnob, Option<&str>)], member: Membership) -> LeafObservation {
        LeafObservation {
            presence: Presence::Exists,
            knobs: knobs
                .iter()
                .map(|(knob, text)| (*knob, text.map(str::to_string)))
                .collect(),
            member,
        }
    }

    fn as_written(member: Membership) -> LeafObservation {
        seen(
            &[
                (CgroupKnob::MemoryHigh, Some("32505856\n")),
                (CgroupKnob::MemoryMax, Some("33554432\n")),
                (CgroupKnob::PidsMax, Some("16\n")),
            ],
            member,
        )
    }

    fn resource(resource: BoundResource, applied: Applied) -> ResourceEnforcement {
        ResourceEnforcement {
            resource,
            declared: 1,
            applied,
            leaf_refused: None,
            notes: Vec::new(),
            cpu_weight: (resource == BoundResource::CpuShare).then_some(50),
        }
    }

    fn enforced() -> Enforcement {
        let resources = vec![
            resource(BoundResource::Memory, Applied::Leaf),
            resource(BoundResource::CpuShare, Applied::Leaf),
            resource(BoundResource::Pids, Applied::Leaf),
        ];
        Enforcement {
            tier: decide_tier(&resources),
            confinement: Confinement::Cooperative,
            resources,
            leaf: true,
            no_leaf: None,
            refused_below: None,
            started_then_killed: false,
            withdrawn: None,
        }
    }

    #[test]
    fn a_knob_that_reads_back_as_written_is_no_drift() {
        assert_eq!(
            judge_drift(&held(), &as_written(Membership::InLeaf)),
            vec![]
        );
        // A knob that could not be read, or was not read at all, is not taken as unchanged.
        let unread = seen(
            &[
                (CgroupKnob::MemoryHigh, Some("32505856")),
                (CgroupKnob::MemoryMax, None),
            ],
            Membership::InLeaf,
        );
        assert_eq!(
            judge_drift(&held(), &unread),
            vec![
                Drift::KnobChanged {
                    knob: CgroupKnob::MemoryMax
                },
                Drift::KnobChanged {
                    knob: CgroupKnob::PidsMax
                },
            ]
        );
    }

    #[test]
    fn a_changed_knob_in_an_existing_leaf_is_reapplied_not_lowered() {
        let raised = seen(
            &[
                (CgroupKnob::MemoryHigh, Some("32505856")),
                (CgroupKnob::MemoryMax, Some("max")),
                (CgroupKnob::PidsMax, Some("16")),
            ],
            Membership::InLeaf,
        );
        let drift = judge_drift(&held(), &raised);
        assert_eq!(
            drift,
            vec![Drift::KnobChanged {
                knob: CgroupKnob::MemoryMax
            }]
        );
        assert_eq!(
            answer_drift(&drift[0], &held()),
            Some(DriftAnswer::Reapply(write(
                CgroupKnob::MemoryMax,
                "33554432"
            )))
        );
        // A knob that never held is nothing to put back; a peak is judged at settle, not here.
        assert_eq!(
            answer_drift(
                &Drift::KnobChanged {
                    knob: CgroupKnob::CpuMax
                },
                &held()
            ),
            None
        );
        assert_eq!(answer_drift(&Drift::PeakOverBound, &held()), None);
    }

    #[test]
    fn a_look_that_could_not_be_read_judges_nothing() {
        let unknown = LeafObservation {
            presence: Presence::Unknown,
            knobs: Vec::new(),
            member: Membership::Elsewhere,
        };
        assert_eq!(
            judge_drift(&held(), &unknown),
            vec![],
            "unknown is not gone"
        );
    }

    #[test]
    fn a_gone_leaf_lowers_every_leaf_held_resource_to_none() {
        let gone = LeafObservation {
            presence: Presence::Gone,
            knobs: Vec::new(),
            member: Membership::Elsewhere,
        };
        let drift = judge_drift(&held(), &gone);
        assert_eq!(drift, vec![Drift::LeafGone], "gone is the whole answer");
        let Some(DriftAnswer::LowerAll(why)) = answer_drift(&drift[0], &held()) else {
            panic!("a gone leaf must lower");
        };
        let before = enforced();
        let after = lower_for(&before, &leaf_held(&before), why);
        assert_eq!(after.tier, EffectiveTier::None);
        assert!(!after.leaf);
        assert_eq!(after.no_leaf, Some(NoLeaf::LeafGone));
        for resource in &after.resources {
            assert_eq!(
                resource.applied,
                Applied::NotApplied {
                    why: NotApplied::LostWhileRunning
                }
            );
            assert_eq!(resource.leaf_refused, Some(NoLeaf::LeafGone));
            assert_eq!(resource.cpu_weight, None, "no weight is held any more");
        }
    }

    #[test]
    fn a_child_seen_elsewhere_lowers_and_an_unknown_membership_does_not() {
        let elsewhere = judge_drift(&held(), &as_written(Membership::Elsewhere));
        assert_eq!(elsewhere, vec![Drift::LeftLeaf]);
        assert_eq!(
            answer_drift(&elsewhere[0], &held()),
            Some(DriftAnswer::LowerAll(NoLeaf::LeftLeaf))
        );
        assert_eq!(
            judge_drift(&held(), &as_written(Membership::Unknown)),
            vec![]
        );
    }

    #[test]
    fn lowering_never_raises_a_tier() {
        // One knob lost of three: the tier falls to None, and the other two still read Leaf.
        let before = enforced();
        let after = lower_for(
            &before,
            &[BoundResource::Pids],
            NoLeaf::KnobRefused {
                knob: CgroupKnob::PidsMax,
            },
        );
        assert_eq!(after.tier, EffectiveTier::None);
        assert!(after.leaf, "the leaf is still there");
        assert_eq!(after.no_leaf, None);
        assert_eq!(after.resources[0].applied, Applied::Leaf);
        // A record already lower than its resources say (a stored tier) stays where it was: a
        // loss never lifts it to what the resources would now compute.
        for stored in [
            EffectiveTier::Bounded,
            EffectiveTier::Delegated,
            EffectiveTier::None,
            EffectiveTier::Unknown,
        ] {
            let mut low = enforced();
            low.tier = stored.clone();
            let lowered = lower_for(&low, &[], NoLeaf::LeafGone);
            assert!(
                tier_rank(&lowered.tier) <= tier_rank(&stored),
                "{stored:?} became {:?}",
                lowered.tier
            );
        }
        // Lowering what is not held in the leaf changes nothing about how it holds.
        let mut rlimited = enforced();
        rlimited.resources[0].applied = Applied::Rlimit;
        rlimited.tier = decide_tier(&rlimited.resources);
        let lowered = lower_for(
            &rlimited,
            &[BoundResource::Memory],
            NoLeaf::KnobRefused {
                knob: CgroupKnob::MemoryMax,
            },
        );
        assert_eq!(lowered.resources[0].applied, Applied::Rlimit);
        assert_eq!(lowered.tier, EffectiveTier::Bounded);
    }

    #[test]
    fn a_lowered_child_below_its_requirement_must_stop() {
        let before = enforced();
        assert!(!must_stop(&before, Some(&EffectiveTier::Enforced)));
        assert!(!must_stop(&before, None));
        let after = lower_for(&before, &leaf_held(&before), NoLeaf::LeftLeaf);
        assert!(must_stop(&after, Some(&EffectiveTier::Enforced)));
        assert!(must_stop(&after, Some(&EffectiveTier::Bounded)));
        assert!(!must_stop(&after, Some(&EffectiveTier::None)));
        assert!(!must_stop(&after, None), "nothing was required");
        // A required tier this build does not know is never met, so it always stops.
        assert!(must_stop(&before, Some(&EffectiveTier::Unknown)));
    }

    /// BD4: each lost resource carries its own reason, and the withdrawal's one reason is the
    /// loss that took the tier below the requirement, losses taken in the record's order (so,
    /// when two qualify, the resource the record lists first).
    #[test]
    fn each_lost_resource_keeps_its_reason_and_the_withdrawal_names_the_deciding_one() {
        let before = enforced();
        let contested = NoLeaf::KnobContested {
            knob: CgroupKnob::PidsMax,
        };
        let refused = NoLeaf::KnobRefused {
            knob: CgroupKnob::MemoryMax,
        };
        // Listed pids first: the record's order, not the list's, decides.
        let lost = [
            (BoundResource::Pids, contested),
            (BoundResource::Memory, refused),
        ];
        let after = lower_each(&before, &lost);
        let of = |resource: BoundResource| {
            after
                .resources
                .iter()
                .find(|entry| entry.resource == resource)
                .cloned()
                .unwrap()
        };
        assert_eq!(of(BoundResource::Memory).leaf_refused, Some(refused));
        assert_eq!(
            of(BoundResource::Memory).applied,
            Applied::NotApplied {
                why: NotApplied::LostWhileRunning
            }
        );
        assert_eq!(of(BoundResource::Pids).leaf_refused, Some(contested));
        assert_eq!(
            of(BoundResource::Pids).applied,
            Applied::NotApplied {
                why: NotApplied::Contested
            }
        );
        assert_eq!(of(BoundResource::CpuShare).applied, Applied::Leaf);
        assert_eq!(
            deciding_cause(&before, &lost, Some(&EffectiveTier::Enforced)),
            Some(refused)
        );
        // Only pids lost: pids decides.
        assert_eq!(
            deciding_cause(
                &before,
                &[(BoundResource::Pids, contested)],
                Some(&EffectiveTier::Enforced)
            ),
            Some(contested)
        );
        // Nothing required: the first lost in the record's order is the lowering's reason.
        assert_eq!(deciding_cause(&before, &lost, None), Some(refused));
        assert_eq!(deciding_cause(&before, &[], None), None);
    }

    /// BB8: a contested knob lowers its resource with its own reason, apart from a lost one.
    #[test]
    fn a_contested_knob_lowers_its_resource_as_contested() {
        let before = enforced();
        let why = NoLeaf::KnobContested {
            knob: CgroupKnob::MemoryMax,
        };
        let after = lower_for(&before, &[BoundResource::Memory], why);
        let memory = after
            .resources
            .iter()
            .find(|resource| resource.resource == BoundResource::Memory)
            .unwrap();
        assert_eq!(
            memory.applied,
            Applied::NotApplied {
                why: NotApplied::Contested
            }
        );
        assert_eq!(memory.leaf_refused, Some(why));
        assert!(after.leaf, "the leaf itself still holds the child");
        assert!(must_stop(&after, Some(&EffectiveTier::Enforced)));
        assert!(!is_contested(CONTESTED_TICKS - 1));
        assert!(is_contested(CONTESTED_TICKS));
        // The new values on the wire, and an older reader's view of them.
        assert_eq!(
            serde_json::to_string(&NotApplied::Contested).unwrap(),
            "\"contested\""
        );
        assert_eq!(
            serde_json::to_value(&why).unwrap(),
            serde_json::json!({"kind": "knob_contested", "knob": "memory_max"})
        );
    }
}
