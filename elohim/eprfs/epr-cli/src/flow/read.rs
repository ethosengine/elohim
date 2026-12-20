//! Shared READ helpers over the flow sidecar — the readers every leg must agree with.
//!
//! Two questions live here, and both are here rather than in a caller because a second answer
//! to either is a defect rather than a duplication.
//!
//! **"What is the latest event on this commitment?"** — lifted VERBATIM from `fulfill`, whose
//! module doc explains at length why the rule is `occurred_at` first and sidecar append order
//! only as the tie-break: `saga-status.py` derives its `regressed` state from the same
//! latest-BY-TIME question, and append order alone diverges under replay/backfill. `fulfill`
//! now calls this one. A reader that disagreed with `fulfill` about "latest" would report a
//! discharged commitment as open, or the reverse, with nothing to distinguish the two.
//!
//! **"What notes stand on this atom?"** — `walk` filters lineage to `Produce`, which is a
//! stability promise its JSON consumers depend on, so notes (which are `Cite` events) are
//! invisible to it BY CONSTRUCTION. That filter is NOT widened. This reader goes to the store
//! directly instead, selecting on the note unit, and leaves `walk`'s contract exactly where it
//! is.
//!
//! Slot parsing carries an unrecognised slot through in [`NoteView::extra`] rather than
//! dropping it: the slot vocabulary is additive by design, and a render that silently discarded
//! a slot it did not know would make the next addition invisible precisely to the readers that
//! need to see it.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;

use chrono::DateTime;
use cid::Cid;
use elohim_epr_rea::{FlowRecord, Magnitude, ReaVerb};
use serde::Serialize;

use super::closures::ClosureIndex;
use super::note::{
    MEASURE_SLOT_PREFIX, NOTE_UNIT, REASON_SLOT_PREFIX, STEWARD_SLOT_PREFIX,
    SWITCHED_TO_SLOT_PREFIX, VERDICT_SLOT_PREFIX,
};

/// A comparable key for an `occurred_at` (RFC3339) string: parses when possible, falls back
/// to raw-string comparison on failure — the exact fallback `saga-status.py`'s `_sort_key`
/// uses (still monotonic for same-precision UTC `Z` timestamps, per its own comment). Cross-
/// variant comparisons (one side parsed, the other raw because it failed to parse) fall back
/// to comparing the two ORIGINAL strings — never panics, never picks an arbitrary ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OccurredAtKey {
    Parsed(DateTime<chrono::FixedOffset>),
    Raw(String),
}

/// The shared history key for note and ledger readers.
///
/// A gate verdict whose judged commit cannot be resolved is deliberately after every dated row;
/// its checkout-HEAD `occurred_at` is legacy transport data, not the verdict's history date.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum HistoryOrderKey {
    Dated(OccurredAtKey),
    GateDateUnknown,
}

impl HistoryOrderKey {
    pub fn dated(occurred_at: &str) -> Self {
        Self::Dated(OccurredAtKey::parse(occurred_at))
    }

    pub fn date_unknown(&self) -> bool {
        matches!(self, Self::GateDateUnknown)
    }
}

impl OccurredAtKey {
    pub fn parse(occurred_at: &str) -> Self {
        match DateTime::parse_from_rfc3339(occurred_at) {
            Ok(dt) => OccurredAtKey::Parsed(dt),
            Err(_) => OccurredAtKey::Raw(occurred_at.to_string()),
        }
    }

    fn raw(&self) -> String {
        match self {
            OccurredAtKey::Parsed(dt) => dt.to_rfc3339(),
            OccurredAtKey::Raw(s) => s.clone(),
        }
    }
}

impl PartialOrd for OccurredAtKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OccurredAtKey {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (OccurredAtKey::Parsed(a), OccurredAtKey::Parsed(b)) => a.cmp(b),
            (OccurredAtKey::Raw(a), OccurredAtKey::Raw(b)) => a.cmp(b),
            // Mixed parse success — one side failed to parse. Fall back to comparing the
            // original strings rather than guessing an ordering across variants.
            (a, b) => a.raw().cmp(&b.raw()),
        }
    }
}

/// Is `a` (an `occurred_at`/`generated_at` RFC3339 string) STRICTLY newer than `b`, by the
/// same comparison rule as [`OccurredAtKey`]?
pub fn is_strictly_newer(a: &str, b: &str) -> bool {
    OccurredAtKey::parse(a) > OccurredAtKey::parse(b)
}

/// The `(action, occurred_at)` of the LATEST event associated with a commitment, ordered by
/// `occurred_at` timestamp. Exact ties retain encounter order within each verb; because
/// Produce timestamps are grouped before Dismiss timestamps, cross-verb ties favor Dismiss
/// regardless of global sidecar append order. This follows `saga-status.py`'s
/// `index_flow_state` tagged-list-then-stable-sort shape.
/// Append order ALONE diverges under replay/backfill: a delayed report can append after a
/// chronologically newer event and would then read as "latest" by position even though it is
/// not by time.
///
/// An event is "associated" the same way `saga-status.py` associates one: a `Produce` naming
/// `commit_cid` directly in its `fulfills`, or a `Dismiss` whose `resource` matches the
/// resource FIRST learned (in append order) from such a `Produce` (Dismiss events carry an
/// empty `fulfills`). Returns `None` if the commitment has no associated events at all.
pub fn commitment_latest_event(
    records: &[(Cid, FlowRecord)],
    commit_cid: &Cid,
) -> Option<(ReaVerb, String)> {
    let mut resource: Option<Cid> = None;
    let mut produce_ts: Vec<String> = Vec::new();
    for (_, record) in records {
        let FlowRecord::Event(e) = record else {
            continue;
        };
        if e.action == ReaVerb::Produce && e.fulfills.contains(commit_cid) {
            if resource.is_none() {
                resource = Some(e.resource);
            }
            produce_ts.push(e.occurred_at.clone());
        }
    }

    let mut dismiss_ts: Vec<String> = Vec::new();
    if let Some(resource) = resource {
        for (_, record) in records {
            let FlowRecord::Event(e) = record else {
                continue;
            };
            if e.action == ReaVerb::Dismiss && e.resource == resource {
                dismiss_ts.push(e.occurred_at.clone());
            }
        }
    }

    if produce_ts.is_empty() {
        return None;
    }

    // Tagged in the same order saga-status builds it: all Produce timestamps (in the order
    // encountered), THEN all Dismiss timestamps (in the order encountered) — a stable sort by
    // time then preserves that relative order among exact ties.
    let mut tagged: Vec<(OccurredAtKey, ReaVerb, String)> = produce_ts
        .into_iter()
        .map(|t| (OccurredAtKey::parse(&t), ReaVerb::Produce, t))
        .chain(
            dismiss_ts
                .into_iter()
                .map(|t| (OccurredAtKey::parse(&t), ReaVerb::Dismiss, t)),
        )
        .collect();
    tagged.sort_by(|a, b| a.0.cmp(&b.0));

    tagged
        .pop()
        .map(|(_, verb, occurred_at)| (verb, occurred_at))
}

/// One note, with its positional slots parsed back out.
#[derive(Debug, Clone, Serialize)]
pub struct NoteView {
    /// The note event's own atom address.
    pub cid: String,
    /// The slot-0 tag (`run:ruling`, `run:correction`, …).
    pub kind: String,
    /// The slot-1 subject — the target's repo-relative path or CID, as the note recorded it.
    pub subject: String,
    /// The event's provider: the claimed identity when one was named, else the commit author.
    pub actor: String,
    pub reason: Option<String>,
    pub switched_to: Option<String>,
    pub verdict: Option<String>,
    pub steward: Option<String>,
    pub occurred_at: String,
    /// The verdict's `env:commit` did not resolve in the repository, so its legacy checkout date
    /// was not used as history. Omitted for every ordinarily dated note.
    #[serde(skip_serializing_if = "is_false")]
    pub date_unknown: bool,
    /// The commitment this note was recorded ON, when it has been rolled up onto a different
    /// atom's screen. `None` for a note on the atom itself. Omitted rather than null so an
    /// un-rolled note's payload is byte-identical to the one emitted before this field existed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// For a note on a path target itself, read through [`notes_across_with`]: whether the bytes
    /// it was written against are the bytes this checkout holds. Omitted everywhere else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<NoteBytes>,
    /// For a note on a path target itself, read through [`notes_across_with`]: the full resource
    /// CID the note was written against. Omitted everywhere else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written_against: Option<String>,
    /// Slots this parser did not recognise, carried through verbatim. The vocabulary is
    /// additive, so a future slot must surface as unknown rather than vanish from the render.
    pub extra: Vec<String>,
}

/// How a note written against a target's bytes compares with the bytes this checkout holds.
///
/// "Differ", never "earlier": a note pins only its `occurred_at` and a resource CID, which say
/// that the bytes are not these, not when they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoteBytes {
    /// The note's resource is the target's current body CID.
    Current,
    /// The note was written against other bytes under the same subject label.
    Differ,
    /// The target path is absent in this checkout; it was located through its witnessed label.
    SubjectAbsent,
}

/// How a source matches a note by its subject label (`classified_as[1]`), beside its address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelMatch {
    /// The label is exactly this repo-relative path.
    Exact(String),
    /// The label is this directory or a path under it; `.` and `""` cover every label.
    Under(String),
}

impl LabelMatch {
    pub fn matches(&self, label: &str) -> bool {
        match self {
            LabelMatch::Exact(path) => label == path,
            LabelMatch::Under(dir) => dir_covers(dir, label),
        }
    }
}

/// Whether the repo-relative directory `dir` covers `path`: the path itself or a path under it,
/// never a sibling that merely shares a prefix, never an absolute or escaping path. `.` and `""`
/// both name the root, which covers every relative path.
pub(crate) fn dir_covers(dir: &str, path: &str) -> bool {
    let dir = dir.trim_end_matches('/');
    let dir = if dir == "." { "" } else { dir };
    if path.starts_with('/') || path.split('/').any(|part| part == "..") {
        return false;
    }
    dir.is_empty() || path == dir || path.starts_with(&format!("{dir}/"))
}

/// What a read drops before its window is cut.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoteFilter<'a> {
    /// Corrections this index marks closed are dropped, however they matched.
    pub closed: Option<&'a ClosureIndex>,
}

/// One place to look for notes, plus the marker to stamp on whatever is found there.
///
/// A screen for an atom needs notes from more than one address: its own, and those of the
/// commitments scoped by it, because a review seat records its verdict ON the commitment it
/// reviewed. Looking each address up separately and concatenating would order each list
/// correctly and the merge wrongly, so every source is folded in ONE pass with ONE sort.
#[derive(Debug, Clone)]
pub struct NoteSource {
    pub resource: Cid,
    /// The marker a rolled-up note carries. `None` for the atom itself.
    pub via: Option<String>,
    /// A subject label that also selects a note here, whatever bytes it was written against.
    /// Only the atom's own source carries one.
    pub label: Option<LabelMatch>,
}

/// Commit author dates already resolved during one context or ledger read.
///
/// Resolving one date starts two git processes, so every read owns one of these and pays that
/// pair at most once for all verdict rows naming the same commit. Failures are cached too: one
/// malformed or unavailable commit must not start the same pair again for every matching row.
#[derive(Default)]
pub(crate) struct CommitDateCache {
    dates: HashMap<String, Option<String>>,
}

/// The notes standing on one atom: `Cite` events whose `resource` is `resource_cid` and whose
/// quantity unit is the note unit, NEWEST FIRST, truncated to `limit`.
///
/// The unit test is the selector, not the verb alone: `Cite` is a general reference verb, and
/// a future citing leg with a different unit must not appear in a note render.
pub fn notes_on(records: &[(Cid, FlowRecord)], resource_cid: &Cid, limit: usize) -> Vec<NoteView> {
    collect_notes(
        None,
        records,
        &[NoteSource {
            resource: *resource_cid,
            via: None,
            label: None,
        }],
        limit,
        None,
    )
}

/// The notes standing on ANY of several addresses, newest first across the merged set,
/// truncated to `limit`. Each note carries the `via` marker of the source it was found at.
pub fn notes_across(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    sources: &[NoteSource],
    limit: usize,
) -> Vec<NoteView> {
    collect_notes(Some(root), records, sources, limit, None)
}

/// The notes standing on any of several addresses OR carrying a source's subject label, newest
/// first, truncated to `limit` after the filter.
///
/// A label matches only a note written against file bytes (a raw-codec resource), never one on a
/// flow record that shares the label. A label-only match that carries a `measure:` slot after its
/// subject is dropped: measure observations are folded arithmetically and would crowd the subject
/// window. A correction the filter's index marks closed is dropped however it matched; a closure
/// note (one carrying `closes:`) stays. A note matched both ways appears once with the address
/// match's `via`. A note found at the labelled source, with no `via`, carries the full resource
/// CID it was written against; a source with no label names no bytes.
pub fn notes_across_with(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    sources: &[NoteSource],
    limit: usize,
    filter: &NoteFilter<'_>,
) -> Vec<NoteView> {
    collect_notes(Some(root), records, sources, limit, Some(filter))
}

fn collect_notes(
    root: Option<&Path>,
    records: &[(Cid, FlowRecord)],
    sources: &[NoteSource],
    limit: usize,
    filter: Option<&NoteFilter<'_>>,
) -> Vec<NoteView> {
    let mut matched: Vec<(HistoryOrderKey, usize, NoteView)> = Vec::new();
    let mut commit_dates = CommitDateCache::default();
    for (index, (cid, record)) in records.iter().enumerate() {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        if !is_note(event) {
            continue;
        }
        let source = match sources
            .iter()
            .find(|source| source.resource == event.resource)
        {
            Some(source) => source,
            None => {
                // A path's label matches only a note written against file bytes: a station or a
                // gap id may share the path's label, and its notes stand on a flow record.
                if event.resource.codec() != super::cites::RAW_CODEC {
                    continue;
                }
                let label = event.classified_as.get(1).map(String::as_str);
                let Some(source) = sources.iter().find(|source| {
                    source
                        .label
                        .as_ref()
                        .zip(label)
                        .is_some_and(|(want, label)| want.matches(label))
                }) else {
                    continue;
                };
                // The tag and the subject come first; a subject that reads `measure:…` is a path.
                if event
                    .classified_as
                    .iter()
                    .skip(2)
                    .any(|slot| slot.starts_with(MEASURE_SLOT_PREFIX))
                {
                    continue;
                }
                source
            }
        };
        if filter
            .and_then(|filter| filter.closed)
            .is_some_and(|closed| {
                event.classified_as.first().map(String::as_str) == Some("run:correction")
                    && closed.is_closed(cid)
            })
        {
            continue;
        }
        let mut view = note_view(cid, event);
        view.via.clone_from(&source.via);
        if source.label.is_some() && view.via.is_none() {
            view.written_against = Some(event.resource.to_string());
        }
        let order = root
            .map(|root| note_history_order(root, &view, &mut commit_dates))
            .unwrap_or_else(|| HistoryOrderKey::dated(&event.occurred_at));
        view.date_unknown = order.date_unknown();
        matched.push((order, index, view));
    }
    // Dated rows are newest first with last append winning exact ties. Unknown verdict dates stay
    // after every dated row (also newest append first), so they cannot consume the bounded window
    // ahead of a verdict whose judged commit is known.
    matched.sort_by(|a, b| match (&a.0, &b.0) {
        (HistoryOrderKey::Dated(a_time), HistoryOrderKey::Dated(b_time)) => {
            b_time.cmp(a_time).then_with(|| b.1.cmp(&a.1))
        }
        (HistoryOrderKey::Dated(_), HistoryOrderKey::GateDateUnknown) => Ordering::Less,
        (HistoryOrderKey::GateDateUnknown, HistoryOrderKey::Dated(_)) => Ordering::Greater,
        (HistoryOrderKey::GateDateUnknown, HistoryOrderKey::GateDateUnknown) => b.1.cmp(&a.1),
    });
    matched
        .into_iter()
        .take(limit)
        .map(|(_, _, view)| view)
        .collect()
}

/// Is this event a NOTE? The unit is the selector, not the verb alone: `Cite` is a general
/// reference verb, and a future citing leg with a different unit must not be read as a note.
///
/// Public because `ledger` asks the same question, and two answers to "is this a note" is how a
/// record starts appearing on one screen and not another.
pub fn is_note(event: &elohim_epr_rea::FlowEvent) -> bool {
    if event.action != ReaVerb::Cite {
        return false;
    }
    matches!(&event.quantity, Magnitude::Count { unit, .. } if unit == NOTE_UNIT)
}

/// One note's positional slots, parsed back out. Public for the same reason [`is_note`] is.
pub fn note_view(cid: &Cid, event: &elohim_epr_rea::FlowEvent) -> NoteView {
    let mut view = NoteView {
        cid: cid.to_string(),
        kind: event.classified_as.first().cloned().unwrap_or_default(),
        subject: event.classified_as.get(1).cloned().unwrap_or_default(),
        actor: event.provider.0.clone(),
        reason: None,
        switched_to: None,
        verdict: None,
        steward: None,
        occurred_at: event.occurred_at.clone(),
        date_unknown: false,
        via: None,
        bytes: None,
        written_against: None,
        extra: Vec::new(),
    };
    for slot in event.classified_as.iter().skip(2) {
        if let Some(rest) = slot.strip_prefix(REASON_SLOT_PREFIX) {
            view.reason = Some(rest.to_string());
        } else if let Some(rest) = slot.strip_prefix(SWITCHED_TO_SLOT_PREFIX) {
            view.switched_to = Some(rest.to_string());
        } else if let Some(rest) = slot.strip_prefix(VERDICT_SLOT_PREFIX) {
            view.verdict = Some(rest.to_string());
        } else if let Some(rest) = slot.strip_prefix(STEWARD_SLOT_PREFIX) {
            view.steward = Some(rest.to_string());
        } else {
            view.extra.push(slot.clone());
        }
    }
    view
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_gate_verdict(view: &NoteView) -> bool {
    view.reason.as_deref() == Some("verdict")
        && view
            .extra
            .iter()
            .any(|slot| slot == "measure:gate-verdict@1")
}

/// A note's history order. Gate verdicts use the judged commit's author date on both legacy and
/// current records; an unresolvable commit is explicitly unknown rather than inheriting HEAD.
pub(crate) fn note_history_order(
    root: &Path,
    view: &NoteView,
    commit_dates: &mut CommitDateCache,
) -> HistoryOrderKey {
    note_history_order_with(view, commit_dates, &mut |commit| {
        super::commit_author_date(root, commit)
    })
}

fn note_history_order_with(
    view: &NoteView,
    commit_dates: &mut CommitDateCache,
    resolve: &mut impl FnMut(&str) -> Option<String>,
) -> HistoryOrderKey {
    if !is_gate_verdict(view) {
        return HistoryOrderKey::dated(&view.occurred_at);
    }
    let mut commits = view
        .extra
        .iter()
        .filter_map(|slot| slot.strip_prefix("env:commit="));
    let commit = commits.next();
    if commits.next().is_none() {
        if let Some(commit) = commit {
            let occurred_at = commit_dates
                .dates
                .entry(commit.to_string())
                .or_insert_with(|| resolve(commit));
            if let Some(occurred_at) = occurred_at {
                return HistoryOrderKey::dated(occurred_at);
            }
        }
    }
    HistoryOrderKey::GateDateUnknown
}

/// A gate verdict's run observation time.
///
/// The outer option distinguishes a gate verdict from every other note. The inner option is
/// absent for a legacy gate verdict (or a malformed duplicate slot), which readers render as
/// unknown rather than falling back to the verdict's historical `occurred_at`.
pub fn gate_verdict_observed_at(view: &NoteView) -> Option<Option<&str>> {
    if !is_gate_verdict(view) {
        return None;
    }
    let mut values = view
        .extra
        .iter()
        .filter_map(|slot| slot.strip_prefix("env:observedAt="));
    let observed = values.next();
    Some(if values.next().is_none() {
        observed
    } else {
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use elohim_epr_rea::{atom_cid, AgentRef, FlowEvent};

    fn cid_of(seed: &str) -> Cid {
        atom_cid(&seed.to_string()).expect("cid")
    }

    /// A file body's content address (raw codec), as `--on <path>` writes it.
    fn bytes_cid(seed: &str) -> Cid {
        super::super::body_cid(seed)
    }

    fn event(
        action: ReaVerb,
        resource: Cid,
        unit: &str,
        fulfills: Vec<Cid>,
        classified_as: &[&str],
        occurred_at: &str,
    ) -> FlowRecord {
        FlowRecord::Event(FlowEvent {
            action,
            provider: AgentRef("agent:reviewer@opus-5".to_string()),
            receiver: AgentRef("repo:ethosengine/elohim".to_string()),
            resource,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: unit.to_string(),
            },
            process: None,
            in_scope_of: cid_of("scope"),
            fulfills,
            satisfies: Vec::new(),
            classified_as: classified_as.iter().map(|s| s.to_string()).collect(),
            occurred_at: occurred_at.to_string(),
        })
    }

    /// The rule `fulfill` has always held, now held in one place: occurred-at FIRST, append
    /// order only as the tie-break. The Dismiss is appended BEFORE the Produce but is
    /// chronologically newer, so append order alone would give the wrong answer.
    #[test]
    fn latest_is_by_occurred_at_with_append_order_only_as_the_tie_break() {
        let commitment = cid_of("commitment");
        let resource = cid_of("resource");
        let records = vec![
            (
                cid_of("r0"),
                event(
                    ReaVerb::Dismiss,
                    resource,
                    "red-run",
                    Vec::new(),
                    &[],
                    "2026-09-04T00:00:00Z",
                ),
            ),
            (
                cid_of("r1"),
                event(
                    ReaVerb::Produce,
                    resource,
                    "green-run",
                    vec![commitment],
                    &[],
                    "2026-09-01T00:00:00Z",
                ),
            ),
        ];
        assert_eq!(
            commitment_latest_event(&records, &commitment),
            Some((ReaVerb::Dismiss, "2026-09-04T00:00:00Z".to_string())),
            "the chronologically newer Dismiss is latest even though it was appended first"
        );
        assert!(is_strictly_newer(
            "2026-09-04T00:00:00Z",
            "2026-09-01T00:00:00Z"
        ));
        assert!(!is_strictly_newer(
            "2026-09-01T00:00:00Z",
            "2026-09-01T00:00:00Z"
        ));
        assert_eq!(commitment_latest_event(&records, &cid_of("other")), None);
    }

    #[test]
    fn notes_on_selects_by_unit_orders_newest_first_and_truncates() {
        let atom = cid_of("atom");
        let records = vec![
            (
                cid_of("n0"),
                event(
                    ReaVerb::Cite,
                    atom,
                    NOTE_UNIT,
                    Vec::new(),
                    &["run:observation", "plan.md", "reason:first"],
                    "2026-09-01T00:00:00Z",
                ),
            ),
            (
                cid_of("n1"),
                event(
                    ReaVerb::Cite,
                    atom,
                    NOTE_UNIT,
                    Vec::new(),
                    &["run:ruling", "plan.md", "reason:second"],
                    "2026-09-02T00:00:00Z",
                ),
            ),
            (
                cid_of("n2"),
                event(
                    ReaVerb::Cite,
                    atom,
                    NOTE_UNIT,
                    Vec::new(),
                    &["run:verdict", "plan.md", "reason:third"],
                    "2026-09-03T00:00:00Z",
                ),
            ),
            // A Cite in a DIFFERENT unit is not a note, and a note on another atom is not ours.
            (
                cid_of("n3"),
                event(
                    ReaVerb::Cite,
                    atom,
                    "some-other-unit",
                    Vec::new(),
                    &["run:observation", "plan.md", "reason:not a note"],
                    "2026-09-09T00:00:00Z",
                ),
            ),
            (
                cid_of("n4"),
                event(
                    ReaVerb::Cite,
                    cid_of("elsewhere"),
                    NOTE_UNIT,
                    Vec::new(),
                    &["run:observation", "other.md", "reason:elsewhere"],
                    "2026-09-09T00:00:00Z",
                ),
            ),
        ];

        let all = notes_on(&records, &atom, 10);
        assert_eq!(all.len(), 3, "unit and resource both select");
        assert_eq!(all[0].reason.as_deref(), Some("third"));
        assert_eq!(all[1].reason.as_deref(), Some("second"));
        assert_eq!(all[2].reason.as_deref(), Some("first"));

        let capped = notes_on(&records, &atom, 2);
        assert_eq!(capped.len(), 2, "the limit truncates the newest window");
        assert_eq!(capped[0].kind, "run:verdict");
    }

    fn note_at(resource: Cid, slots: &[&str], occurred_at: &str) -> FlowRecord {
        event(
            ReaVerb::Cite,
            resource,
            NOTE_UNIT,
            Vec::new(),
            slots,
            occurred_at,
        )
    }

    fn own(resource: Cid, label: &str) -> NoteSource {
        NoteSource {
            resource,
            via: None,
            label: Some(LabelMatch::Exact(label.to_string())),
        }
    }

    fn read(
        records: &[(Cid, FlowRecord)],
        sources: &[NoteSource],
        closed: Option<&ClosureIndex>,
    ) -> Vec<NoteView> {
        notes_across_with(
            Path::new("/nonexistent-root"),
            records,
            sources,
            10,
            &NoteFilter { closed },
        )
    }

    #[test]
    fn a_label_arm_finds_a_note_pinned_to_other_bytes() {
        let now = bytes_cid("bytes-now");
        let before = bytes_cid("bytes-before");
        let records = vec![(
            cid_of("n0"),
            note_at(
                before,
                &["run:correction", "docs/a.md", "reason:STALE: drifted"],
                "2026-09-01T00:00:00Z",
            ),
        )];
        let address_only = NoteSource {
            resource: now,
            via: None,
            label: None,
        };
        assert!(
            notes_across(
                Path::new("/nonexistent-root"),
                &records,
                &[address_only],
                10
            )
            .is_empty(),
            "a source with no label sees only its address, not earlier bytes"
        );
        let found = read(&records, &[own(now, "docs/a.md")], None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].via, None);
        assert_eq!(
            found[0].written_against.as_deref(),
            Some(before.to_string().as_str()),
            "the note names the bytes it was written against"
        );
        assert!(read(&records, &[own(now, "docs/b.md")], None).is_empty());
    }

    #[test]
    fn a_measure_observation_is_admitted_by_address_only() {
        let now = bytes_cid("bytes-now");
        let slots = [
            "run:observation",
            "docs/a.md",
            "reason:measured",
            "measure:size@1",
            "value:3",
        ];
        let by_label = vec![(
            cid_of("m0"),
            note_at(bytes_cid("bytes-before"), &slots, "2026-09-01T00:00:00Z"),
        )];
        assert!(
            read(&by_label, &[own(now, "docs/a.md")], None).is_empty(),
            "a fold on other bytes does not crowd the subject window"
        );
        let by_address = vec![(cid_of("m1"), note_at(now, &slots, "2026-09-01T00:00:00Z"))];
        assert_eq!(read(&by_address, &[own(now, "docs/a.md")], None).len(), 1);
    }

    #[test]
    fn a_closed_correction_is_dropped_before_the_window() {
        let now = bytes_cid("bytes-now");
        let correction = cid_of("correction");
        let closes = format!("closes:{correction}");
        let mut records = vec![(
            correction,
            note_at(
                now,
                &["run:correction", "docs/a.md", "reason:STALE: wrong"],
                "2026-09-01T00:00:00Z",
            ),
        )];
        for day in 2..=4 {
            records.push((
                cid_of(&format!("older-{day}")),
                note_at(
                    now,
                    &["run:observation", "docs/a.md", "reason:aside"],
                    &format!("2026-08-0{day}T00:00:00Z"),
                ),
            ));
        }
        records.push((
            cid_of("closure"),
            note_at(
                bytes_cid("bytes-after"),
                &["run:observation", "docs/a.md", "reason:repaired", &closes],
                "2026-09-02T00:00:00Z",
            ),
        ));
        let index = super::super::closures::index(&records);
        assert!(index.is_closed(&correction));
        let shown = notes_across_with(
            Path::new("/nonexistent-root"),
            &records,
            &[own(now, "docs/a.md")],
            2,
            &NoteFilter {
                closed: Some(&index),
            },
        );
        let reasons: Vec<&str> = shown.iter().filter_map(|n| n.reason.as_deref()).collect();
        assert_eq!(
            reasons,
            vec!["repaired", "aside"],
            "the closed correction leaves before the window is cut; its closure stays"
        );
        assert_eq!(
            read(&records, &[own(now, "docs/a.md")], None).len(),
            5,
            "without an index nothing is dropped"
        );
    }

    #[test]
    fn a_flow_record_under_a_paths_label_is_not_that_files_note() {
        let now = bytes_cid("bytes-now");
        let slots = ["run:observation", "hab/Station", "reason:on the station"];
        // A station `hab/Station` (or a gap id) and a file `hab/Station` share the label; the
        // station's note stands on an intent or commitment, never on file bytes.
        let on_a_record = vec![(
            cid_of("n0"),
            note_at(cid_of("commitment"), &slots, "2026-09-01T00:00:00Z"),
        )];
        assert!(
            read(&on_a_record, &[own(now, "hab/Station")], None).is_empty(),
            "a note on a flow record is not the file's note"
        );
        let on_earlier_bytes = vec![(
            cid_of("n1"),
            note_at(bytes_cid("bytes-before"), &slots, "2026-09-01T00:00:00Z"),
        )];
        assert_eq!(
            read(&on_earlier_bytes, &[own(now, "hab/Station")], None).len(),
            1
        );
    }

    #[test]
    fn a_subject_named_like_a_measure_slot_is_not_a_measure() {
        let now = bytes_cid("bytes-now");
        let records = vec![(
            cid_of("n0"),
            note_at(
                bytes_cid("bytes-before"),
                &[
                    "run:correction",
                    "measure:notes.md",
                    "reason:STALE: drifted",
                ],
                "2026-09-01T00:00:00Z",
            ),
        )];
        assert_eq!(
            read(&records, &[own(now, "measure:notes.md")], None).len(),
            1,
            "only a measure slot marks a measure, not a subject that reads like one"
        );
    }

    #[test]
    fn a_source_with_no_path_label_names_no_bytes() {
        let commitment = cid_of("commitment");
        let records = vec![(
            cid_of("n0"),
            note_at(
                commitment,
                &["run:observation", "epic#1", "reason:on the commitment"],
                "2026-09-01T00:00:00Z",
            ),
        )];
        let found = read(
            &records,
            &[NoteSource {
                resource: commitment,
                via: None,
                label: None,
            }],
            None,
        );
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].written_against, None,
            "a target with no path has no file bytes to name"
        );
    }

    #[test]
    fn under_matches_a_file_in_the_directory_but_not_a_sibling_prefix() {
        let under = LabelMatch::Under("genesis/agentic".into());
        assert!(under.matches("genesis/agentic"));
        assert!(under.matches("genesis/agentic/bin/pool-preflight.sh"));
        assert!(!under.matches("genesis/agentic-old/file.md"));
        assert!(!under.matches("genesis"));
        assert!(!under.matches("/genesis/agentic/x"));
        assert!(!under.matches("genesis/agentic/../x"));
        assert!(LabelMatch::Under("genesis/agentic/".into()).matches("genesis/agentic/x"));
        for root in [".", "", "./"] {
            assert!(
                LabelMatch::Under(root.into()).matches("any/path.md"),
                "{root:?}"
            );
        }
        assert!(LabelMatch::Exact("a.md".into()).matches("a.md"));
        assert!(!LabelMatch::Exact("a.md".into()).matches("a.md/b"));
    }

    #[test]
    fn one_note_matched_by_both_arms_appears_once() {
        let now = cid_of("bytes-now");
        let commitment = cid_of("commitment");
        let records = vec![(
            cid_of("n0"),
            note_at(
                commitment,
                &["run:verdict", "docs/a.md", "reason:ok", "verdict:approved"],
                "2026-09-01T00:00:00Z",
            ),
        )];
        let sources = [
            own(now, "docs/a.md"),
            NoteSource {
                resource: commitment,
                via: Some("a#1".into()),
                label: None,
            },
        ];
        let found = read(&records, &sources, None);
        assert_eq!(found.len(), 1, "one note, once");
        assert_eq!(
            found[0].via.as_deref(),
            Some("a#1"),
            "the address match's via wins"
        );
        assert_eq!(
            found[0].written_against, None,
            "a rolled-up note is not on the target"
        );
    }

    #[test]
    fn every_slot_parses_back_out_and_an_unknown_one_is_carried_never_dropped() {
        let atom = cid_of("atom");
        let records = vec![(
            cid_of("n0"),
            event(
                ReaVerb::Cite,
                atom,
                NOTE_UNIT,
                Vec::new(),
                &[
                    "run:verdict",
                    "genesis/plan.md",
                    "reason:the gate line is present",
                    "switched-to:a different approach",
                    "verdict:approved",
                    "steward:author@example.test",
                    "future-slot:not yet invented",
                ],
                "2026-09-05T00:00:00Z",
            ),
        )];
        let view = &notes_on(&records, &atom, 5)[0];
        assert_eq!(view.kind, "run:verdict");
        assert_eq!(view.subject, "genesis/plan.md");
        assert_eq!(view.actor, "agent:reviewer@opus-5");
        assert_eq!(view.reason.as_deref(), Some("the gate line is present"));
        assert_eq!(view.switched_to.as_deref(), Some("a different approach"));
        assert_eq!(view.verdict.as_deref(), Some("approved"));
        assert_eq!(view.steward.as_deref(), Some("author@example.test"));
        assert_eq!(
            view.extra,
            vec!["future-slot:not yet invented".to_string()],
            "an unrecognised slot is carried through, never dropped"
        );
    }

    #[test]
    fn repeated_gate_verdict_commit_dates_are_resolved_once_per_read() {
        let atom = cid_of("atom");
        let record = event(
            ReaVerb::Cite,
            atom,
            NOTE_UNIT,
            Vec::new(),
            &[
                "run:observation",
                ".",
                "reason:verdict",
                "measure:gate-verdict@1",
                "env:commit=abc123",
            ],
            "2026-11-25T00:00:00Z",
        );
        let FlowRecord::Event(event) = record else {
            unreachable!("the fixture builds an event")
        };
        let view = note_view(&cid_of("verdict"), &event);
        let mut commit_dates = CommitDateCache::default();
        let mut resolutions = 0;
        let mut resolve = |commit: &str| {
            resolutions += 1;
            assert_eq!(commit, "abc123");
            Some("2026-11-24T12:34:56Z".to_string())
        };

        let first = note_history_order_with(&view, &mut commit_dates, &mut resolve);
        let second = note_history_order_with(&view, &mut commit_dates, &mut resolve);

        assert_eq!(first, HistoryOrderKey::dated("2026-11-24T12:34:56Z"));
        assert_eq!(second, first);
        assert_eq!(
            resolutions, 1,
            "one commit starts one resolver call per read"
        );
    }
}
