//! Pure feedback readings ported from the FC4 executable model (R9–R17).

use serde::{Deserialize, Serialize};

/// The model's closed reading vocabulary, in precedence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reading {
    Reopened,
    StaleEmitter,
    CureAvailable,
    OnWatch,
    Retired,
    Superseded,
    ReviewDue,
    Unrecorded,
    Open,
}

/// Boolean predicates supplied by the model; absent predicates are false.
/// Unknown keys and non-Boolean values are errors, not ignored evidence.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Facts {
    /// R9: At least one observation did not pass.
    pub failed: bool,
    /// R1, R5, R12: At least one covered session record remains.
    pub covered_records: bool,
    /// R4, R12, R18: The latest entry by SemVer precedence in the head declaration is cured; its
    /// release identifies the cure even if never taken.
    pub cure_present: bool,
    /// R2, R5 and R12, R5, R13: The device holds at least one aggregate; a retire on
    /// cure-available makes the present cure the unit's current cure and leaves existing
    /// aggregates and notes as they are.
    pub aggregates: bool,
    /// R6, R5, R12, R14: Aggregates exist and every named participant passed in a session later
    /// than the retire that made the present cure current, followed by a quiet watch; unnamed
    /// aggregates cannot qualify.
    pub retire_met: bool,
    /// R3, R14: A note is held for the current cure, selected by the latest compaction or
    /// ruling.
    pub note: bool,
    /// R10, R18: A failure counts against the latest cured entry at or before its emitter in the
    /// head declaration.
    pub recurred: bool,
    /// R10, R18: Every counted-against release has a later cured entry in the head declaration
    /// (withdrawn is insufficient); every counted-against condition has a holding edge after the
    /// observation OR a release cure is present.
    pub cured_again: bool,
    /// R11: The newest failure came from a release behind the head, after that head landed.
    pub pin_lag: bool,
    /// R11: A later observation than the newest failure came from the head release.
    pub later_head: bool,
    /// R15: The unit emitter is not a known release.
    pub unknown_release: bool,
    /// R15: The known emitter has passed its validity horizon with no cure present; excludes
    /// unknownRelease.
    pub horizon_no_cure: bool,
    /// R15: A declared claim names this claim in supersedes.
    pub superseded: bool,
    /// R10, R13, R14, R18: Observation or declared withdrawal counter-evidence counts against the
    /// current cure, even if a later entry cures again.
    pub current_cure_counted_against: bool,
    /// R12, R5: A cure is present and its identity differs from the current cure.
    pub different_cure: bool,
    /// R1, R12, R13, R14: The constant is true and the unit holds at least one kept record,
    /// person-written or commitment-tied.
    pub kept_record_holds: bool,
}

/// Apply the first matching R9–R16 clause; no recorded failure yields no reading.
#[must_use]
pub fn read(facts: &Facts) -> Option<Reading> {
    // R9: no failure on record.
    if !facts.failed {
        return None;
    }
    // R10 (R18): recurrence without a later cure wins.
    if facts.recurred && !facts.cured_again {
        return Some(Reading::Reopened);
    }
    // R11: a later head observation clears pin lag.
    if facts.pin_lag && !facts.later_head {
        return Some(Reading::StaleEmitter);
    }
    // R12 (R1, R5): a kept record blocks both cure-available branches.
    if !facts.kept_record_holds
        && facts.cure_present
        && (facts.covered_records
            || (facts.aggregates && facts.current_cure_counted_against && facts.different_cure))
    {
        return Some(Reading::CureAvailable);
    }
    // R13: aggregates await retirement without current-cure counter-evidence.
    if !facts.kept_record_holds
        && facts.aggregates
        && !facts.retire_met
        && !facts.note
        && !facts.current_cure_counted_against
    {
        return Some(Reading::OnWatch);
    }
    // R14: retirement criteria or a note, without current-cure counter-evidence.
    if !facts.kept_record_holds
        && (facts.retire_met || facts.note)
        && !facts.current_cure_counted_against
    {
        return Some(Reading::Retired);
    }
    // R15: supersession precedes horizon and unknown release.
    if facts.superseded {
        return Some(Reading::Superseded);
    }
    // R15: validity horizon without a cure.
    if facts.horizon_no_cure {
        return Some(Reading::ReviewDue);
    }
    // R15: an unknown emitter release.
    if facts.unknown_release {
        return Some(Reading::Unrecorded);
    }
    // R16: remaining failed units stay open.
    Some(Reading::Open)
}

/// R17 summary vocabulary from FC4 `reading-to-state.json`.
/// No reading or an unknown release sends no summary; retirement sends `cured`
/// until a note for the current cure exists. This function does not re-read facts.
#[must_use]
pub fn summary_state(reading: Option<Reading>, facts: &Facts) -> Option<&'static str> {
    if facts.unknown_release {
        return None;
    }
    match reading? {
        Reading::Reopened => Some("reopened"),
        Reading::CureAvailable | Reading::ReviewDue | Reading::Open => Some("open"),
        Reading::OnWatch => Some("cured"),
        Reading::Retired => Some(if facts.note { "retired" } else { "cured" }),
        Reading::StaleEmitter | Reading::Superseded | Reading::Unrecorded => None,
    }
}
