//! Rule row for shard protocol egress.

use super::{NoRecord, RecordsUnavailable, Rule, RuleSet, Status};
use crate::reach_verifier::{EgressPlane, Proof};

/// Adoption state for this plane.
pub const STATUS: Status = Status::Pending("P4");

/// Shard behavior, including the pre-existing private custody gate.
pub const RULES: RuleSet = RuleSet {
    plane: EgressPlane::P2pShard,
    open: Rule::Permit,
    community: Rule::Permit,
    bound: Rule::Permit,
    private: Rule::Custody,
    unknown: Rule::Permit,
    min_proof: Proof::SelfAssertedBinding,
    no_record: NoRecord::Permit,
    records_unavailable: RecordsUnavailable::Refuse,
    status: STATUS,
};

/// Raw placement volunteers bytes for onward distribution. A permitted
/// point read alone is insufficient. The sender and receiver must also
/// apply the cross-peer distribution floor before placement.
pub(crate) fn permits_raw_placement(reach: &str) -> bool {
    RULES.rule_for(reach) == Rule::Permit
        && crate::db::content_diesel::is_distribution_safe_reach(reach)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_placement_excludes_scoped_and_unrecognized_reaches() {
        for reach in ["commons", "public", "community"] {
            assert!(permits_raw_placement(reach), "{reach}");
        }
        for reach in [
            "familiar", "trusted", "intimate", "self", "private", "unknown", "",
        ] {
            assert!(!permits_raw_placement(reach), "{reach}");
        }
    }
}
