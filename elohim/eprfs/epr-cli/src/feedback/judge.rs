//! Pure feedback readings ported from the FC4 executable model (R9–R17).

use serde::{Deserialize, Serialize};

/// Decision 10 of the lifecycle design's section 16. Ruled by the steward on 2026-11-29: true
/// (section 16, item 13). The other value stays for the model's lives that show what was turned down.
/// true: authored reports hold until closed; commitment ties hold until fulfilled.
/// false retains the historical rejected posture for regression lives.
pub const KEPT_REPORT_HOLDS_A_CLAIM_OPEN: bool = true;

/// The model's closed reading vocabulary, in precedence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reading {
    Reopened,
    StaleEmitter,
    CureAvailable,
    OnWatch,
    Retired,
    // position: closed-precedence
    Closed,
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
    /// R1, R12–R14: The constant is true and an author hold or commitment tie remains active.
    pub kept_record_holds: bool,
    /// No aggregates, and every held record is authored, closed and free of an active tie.
    pub closed: bool,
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
    // position: closed-precedence
    // Counter-evidence and R12–R14 precede author closure.
    if facts.closed {
        return Some(Reading::Closed);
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
        // position: closed-summary
        // position: closed-with-cure-present
        // A shipped cure does not turn author closure into evidence that it worked.
        Reading::Closed => None,
        Reading::StaleEmitter | Reading::Superseded | Reading::Unrecorded => None,
    }
}

/// A model release keeps its spelling/type for JS strict equality in R11.
/// Precedence is separate: build metadata is ignored and numeric identifiers have
/// no fixed-width integer limit (model compareRelease, R1–R4).
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    source: ReleaseSource,
    core: Vec<String>,
    pre: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
enum ReleaseSource {
    Number(f64),
    Text(String),
}

impl Release {
    /// Parse a recorded version using the same validation as model deserialization,
    /// without constructing a JSON value or changing release equality.
    pub fn parse(text: &str) -> Result<Self, serde::de::value::Error> {
        Self::deserialize(serde::de::value::StrDeserializer::new(text))
    }

    /// Compare model precedence, ignoring build metadata and original spelling.
    #[must_use]
    pub fn compare(&self, other: &Self) -> std::cmp::Ordering {
        compare_release(self, other)
    }
}

impl<'de> Deserialize<'de> for Release {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let source = ReleaseSource::deserialize(deserializer)?;
        let text = match &source {
            // JS renders integers below 1e21 without an exponent. Other numbers
            // cannot form the model's three BigInt core identifiers.
            ReleaseSource::Number(n)
                if n.is_finite() && *n >= 0.0 && *n < 1e21 && n.fract() == 0.0 =>
            {
                format!("{}.0.0", if *n == 0.0 { 0.0 } else { *n })
            }
            ReleaseSource::Number(_) => {
                return Err(serde::de::Error::custom(
                    "release number must abbreviate MAJOR.0.0",
                ));
            }
            ReleaseSource::Text(text) => text.clone(),
        };
        let without_build = text.split('+').next().unwrap_or_default();
        let (core, pre) = without_build
            .split_once('-')
            .map_or((without_build, None), |(c, p)| (c, Some(p)));
        let core: Vec<String> = core.split('.').map(str::to_owned).collect();
        if core.len() != 3 || core.iter().any(|s| !numeric_identifier(s)) {
            return Err(serde::de::Error::custom(
                "release needs three numeric core identifiers",
            ));
        }
        let pre = pre.map(|p| p.split('.').map(str::to_owned).collect::<Vec<_>>());
        if pre.as_ref().is_some_and(|parts| {
            parts
                .iter()
                .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        }) {
            return Err(serde::de::Error::custom(
                "invalid release prerelease identifiers",
            ));
        }
        Ok(Self { source, core, pre })
    }
}

fn numeric_identifier(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

// Equivalent to comparing the model's nonnegative BigInts, without narrowing.
fn compare_numeric(a: &str, b: &str) -> std::cmp::Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn compare_release(a: &Release, b: &Release) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    for (a, b) in a.core.iter().zip(&b.core) {
        let order = compare_numeric(a, b);
        if order != Ordering::Equal {
            return order;
        }
    }
    match (&a.pre, &b.pre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            for (a, b) in a.iter().zip(b) {
                let order = match (numeric_identifier(a), numeric_identifier(b)) {
                    (true, true) => compare_numeric(a, b),
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    (false, false) => a.cmp(b),
                };
                if order != Ordering::Equal {
                    return order;
                }
            }
            a.len().cmp(&b.len())
        }
    }
}

/// The alternate order remains only to replay the model's rejected-position lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClosedPrecedence {
    CounterEvidenceFirst,
    CloseFirst,
}

/// Read a stock fixture's explicit posture; the real adapter uses `read`.
#[must_use]
pub fn read_with_precedence(facts: &Facts, precedence: ClosedPrecedence) -> Option<Reading> {
    // position: closed-precedence
    if precedence == ClosedPrecedence::CloseFirst && facts.failed && facts.closed {
        Some(Reading::Closed)
    } else {
        read(facts)
    }
}

/// The entire model unit, including fields only its event handlers read.
/// No field is omitted or flattened; unknown names at every level are errors.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stock {
    pub kept_report_holds_open: bool,
    pub closed_precedence: ClosedPrecedence,
    pub tick: u64,
    pub session: u64,
    pub emitter: Option<Release>,
    pub head: Option<Release>,
    pub landed: u64,
    pub known: bool,
    pub records: Vec<StockRecord>,
    pub observations: Vec<StockObservation>,
    pub aggregates: Vec<StockAggregate>,
    pub cures: Vec<StockCondition>,
    pub declaration: Vec<StockDeclaration>,
    pub notes: Vec<StockNote>,
    pub current: Option<String>,
    pub current_at: u64,
    pub current_session: u64,
    pub condition: Option<String>,
    pub holding: bool,
    pub watch: u64,
    pub superseded: bool,
    pub horizon: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StockRecord {
    pub session: u64,
    pub kind: String,
    pub participant: Option<String>,
    pub at: Option<u64>,
    pub measurement: Option<StockMeasurement>,
    pub id: Option<String>,
    pub commitment: Option<String>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub authored: bool,
    #[serde(default)]
    pub fulfilled: bool,
    pub automatic: Option<bool>,
}

impl StockRecord {
    #[must_use]
    pub fn is_authored(&self) -> bool {
        self.kind == "kept" || self.authored
    }

    #[must_use]
    pub fn record_id(&self) -> String {
        self.id
            .clone()
            .unwrap_or_else(|| format!("session:{}", self.session))
    }
}

/// Supplied measurements are decoded, never computed by this judge.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StockMeasurement {
    pub session: u64,
    pub day: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct StockDetail {
    pub dropped: u64,
    pub sessions: u64,
    pub first_day: String,
    pub last_day: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StockObservation {
    pub at: u64,
    pub session: u64,
    pub release: Option<Release>,
    pub participant: Option<String>,
    pub record: Option<String>,
    pub passed: bool,
    pub after_head: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StockAggregate {
    pub cure: String,
    pub participant: Option<String>,
    pub at: u64,
    pub session: u64,
    pub count: std::num::NonZeroU64,
    pub detail: StockDetail,
    #[serde(default)]
    pub stands_for: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StockCondition {
    pub id: String,
    pub kind: String,
    pub at: u64,
    pub compacted_at: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StockDeclaration {
    pub id: String,
    pub kind: String,
    pub release: Release,
    pub state: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StockNote {
    pub cure: Option<String>,
    pub at: u64,
    pub count: std::num::NonZeroU64,
    pub detail: StockDetail,
}

// max_by returns the last equal maximum, matching stable sort(...).at(-1).
fn latest_entry(stock: &Stock) -> Option<&StockDeclaration> {
    stock
        .declaration
        .iter()
        .max_by(|a, b| compare_release(&a.release, &b.release))
}

fn latest_cured<'a>(stock: &'a Stock, release: &Release) -> Option<&'a StockDeclaration> {
    stock
        .declaration
        .iter()
        .filter(|c| c.state == "cured" && compare_release(&c.release, release).is_le())
        .max_by(|a, b| compare_release(&a.release, &b.release))
}

fn release_present(stock: &Stock) -> Option<&StockDeclaration> {
    latest_entry(stock).filter(|entry| entry.state == "cured")
}

// R10 (D4), R12 (D5): release evidence takes priority, otherwise last holding edge.
fn present(stock: &Stock) -> Option<&str> {
    release_present(stock).map(|c| c.id.as_str()).or_else(|| {
        stock
            .holding
            .then(|| stock.cures.iter().rev().find(|c| c.kind == "condition"))
            .flatten()
            .map(|c| c.id.as_str())
    })
}

enum Recurrence<'a> {
    Release(&'a StockDeclaration),
    Condition {
        observation: &'a StockObservation,
        cure: &'a StockCondition,
    },
}

impl Recurrence<'_> {
    fn id(&self) -> &str {
        match self {
            Self::Release(c) => &c.id,
            Self::Condition { cure, .. } => &cure.id,
        }
    }
}

fn recurrences(stock: &Stock) -> Vec<Recurrence<'_>> {
    let mut result = Vec::new();
    // R10 (D4): only when no release qualifies do compacted conditions count.
    for observation in stock.observations.iter().filter(|o| !o.passed) {
        if let Some(cure) = observation
            .release
            .as_ref()
            .and_then(|release| latest_cured(stock, release))
        {
            result.push(Recurrence::Release(cure));
        } else {
            for cure in stock.cures.iter().filter(|c| {
                c.kind == "condition" && c.compacted_at.is_some_and(|at| at < observation.at)
            }) {
                result.push(Recurrence::Condition { observation, cure });
            }
        }
    }
    // R18: withdrawals retain counter-evidence only for the current cure.
    for entry in stock.declaration.iter().filter(|e| e.state == "withdrawn") {
        if let Some(cure) = latest_cured(stock, &entry.release) {
            if Some(cure.id.as_str()) == stock.current.as_deref() {
                result.push(Recurrence::Release(cure));
            }
        }
    }
    result
}

/// Derive the model's seventeen facts, clause for clause, from held stock only.
#[must_use]
pub fn facts(stock: &Stock) -> Facts {
    let failures: Vec<_> = stock.observations.iter().filter(|o| !o.passed).collect();
    let last = failures.last();
    let recurrence = recurrences(stock);
    let cure = present(stock);
    // R6: every aggregate participant needs a later-session pass and quiet watch.
    let retire_met = !stock.aggregates.is_empty()
        && stock.aggregates.iter().all(|a| {
            a.participant.is_some()
                && stock.observations.iter().any(|o| {
                    o.passed
                        && o.participant == a.participant
                        && o.session > stock.current_session
                        && stock.watch > o.at
                        && !failures.iter().any(|f| f.at > o.at)
                })
        });
    Facts {
        failed: !failures.is_empty(), // R9
        // position: fulfilled-resolution
        // position: released-tie-cure
        // A released tie drains as a covered record does, unless an aggregate stands for it.
        covered_records: stock.records.iter().any(|r| {
            r.kind == "covered"
                || (r.kind == "tied"
                    && r.fulfilled
                    && !stock
                        .aggregates
                        .iter()
                        .any(|a| a.stands_for.contains(&r.record_id())))
        }), // R1, R5, R12
        cure_present: cure.is_some(), // R4, R12, R18
        different_cure: cure.is_some_and(|id| Some(id) != stock.current.as_deref()), // R12 (D5)
        aggregates: !stock.aggregates.is_empty(), // R2, R5, R13
        retire_met,                   // R6
        note: stock.notes.iter().any(|n| n.cure == stock.current), // R3, R14
        recurred: !recurrence.is_empty(), // R10, R18
        cured_again: !recurrence.is_empty()
            && recurrence.iter().all(|r| match r {
                // R10 (D4): a later holding edge, or any present release cure.
                Recurrence::Condition { observation, .. } => {
                    release_present(stock).is_some()
                        || stock
                            .cures
                            .iter()
                            .any(|n| n.kind == "condition" && n.at > observation.at)
                }
                // R4, R10: a later cured release, never merely withdrawn.
                Recurrence::Release(c) => stock
                    .declaration
                    .iter()
                    .any(|n| n.state == "cured" && compare_release(&n.release, &c.release).is_gt()),
            }),
        current_cure_counted_against: recurrence
            .iter()
            .any(|r| Some(r.id()) == stock.current.as_deref()), // R10, R18
        // position: closed-reading
        // position: fulfilled-resolution
        // An author's report holds until its author closes it; a tie holds until fulfilment.
        kept_record_holds: stock.kept_report_holds_open
            && stock
                .records
                .iter()
                .any(|r| (r.is_authored() && !r.closed) || (r.kind == "tied" && !r.fulfilled)), // R1, R12–R14
        // position: closed-reading
        closed: stock.aggregates.is_empty()
            && !stock.records.is_empty()
            && stock
                .records
                .iter()
                .all(|r| r.is_authored() && r.closed && (r.kind != "tied" || r.fulfilled)),
        pin_lag: last.is_some_and(|last| {
            stock.head.as_ref().is_some_and(|head| {
                last.release
                    .as_ref()
                    .is_some_and(|release| compare_release(release, head).is_lt())
                    && last.after_head
                    && last.at > stock.landed
            })
        }), // R11
        // R11: JS === compares original release type/spelling, not precedence.
        later_head: last.is_some_and(|last| {
            stock.observations.iter().any(|o| {
                o.release.as_ref().map(|r| &r.source) == stock.head.as_ref().map(|r| &r.source)
                    && o.at > last.at
            })
        }),
        unknown_release: !stock.known, // R15
        horizon_no_cure: stock.known && stock.horizon && cure.is_none(), // R15
        superseded: stock.superseded,  // R15
    }
}
