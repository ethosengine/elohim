//! `epr flow carry admit-verdict`: may a lander reuse a gate verdict some device recorded for
//! (project, closure, commit)? One closed answer, and nothing written under any outcome.
//!
//! A verdict that names no grant is admitted as today's reuse admits it: this device's own, or a
//! device the roster admits as the steward's (the same `DeviceFold` admission `epr peer verdicts`
//! and the carry claim read). A verdict that names a grant (`env:grant=<commitment cid>`, the
//! producer contract slice 3 writes) is admitted only when that grant covers the runner, the
//! project and the miss's ref, and held **when the verdict was recorded** (`env:observedAt`), so
//! an expiry or a revocation after the verdict is a lawful end and leaves it admissible, while any
//! void refuses every verdict under the grant, before or after it.
//!
//! A verdict's own `grant=` slot authenticates nothing: a carried run's recorder is code the
//! candidate supplied, which can write any slot. So a granted verdict is admitted only beside a
//! [`CarrierRecord`] from the same device, written by the trusted carrier after the recipe exits,
//! that agrees with it field for field. Nothing writes that record yet (the producer slice does),
//! so today every verdict that names a grant refuses `no-carrier-record`, by design.
//!
//! Two grant readings. On the device whose flow log holds the grant Commitment, the full local
//! audit runs with its time set to the verdict's (`verify_commitment_as_of`). On any other device
//! the Commitment and its clause are absent by design, so the reading is the grant `Cite` folded
//! from the verdict's own device. The Cite is not the grant (its CID cannot be recomputed from it):
//! it is read as that device's fold-authenticated statement of the grant's coverage and window,
//! never as the Commitment.

use std::path::Path;

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord, ReaVerb};
use serde::Serialize;

use super::grant::{
    grant_is_voided, one_slot, verify_commitment_as_of, GRANT_KIND, PROJECT_PREFIX, REF_PREFIX,
    RUNNER_PREFIX,
};
use crate::covenant::glob_matches;
use crate::flow::misses;
use crate::flow::note::{ENV_SLOT_PREFIX, MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::{via_device, FlowResult};

const GATE_VERDICT_MEASURE: &str = "gate-verdict@1";
const SHARED_BRANCHES: [&str; 2] = ["dev", "main"];
const HEADS_PREFIX: &str = "refs/heads/";

/// The closed set of answers. Three admit; every other one refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum AdmitReason {
    /// `--own`: this device's own verdict, naming no grant.
    OwnDevice,
    /// A device the roster admits as the steward's, its verdict naming no grant.
    StewardDevice,
    /// The verdict names a grant that covers it and held when it was recorded.
    Granted,
    /// No verdict from that device matches the project, closure and commit.
    NoVerdict,
    /// `--device`, but this workspace stands on no roster, so it can admit no device.
    NotADevice,
    /// `--device` names a device this roster does not admit.
    UnknownDevice,
    /// A carried verdict names no grant, or names one this device can read no record of.
    NoGrant,
    /// The verdict names a grant but carries no readable `observedAt` to judge it at.
    NoRecordedTime,
    /// The grant's records fail a check (named in `checks`).
    GrantNotVerified,
    /// The verdict was recorded before the grant's `validFrom` or at or after its `validUntil`.
    OutsideWindow,
    /// A void names the grant: no verdict under it is admitted, before or after the void.
    Voided,
    /// The grant's refs, or the miss's ref, name a shared branch (`dev` or `main`).
    TargetRefused,
    /// No miss this device can read names the commit, so the ref the grant must cover is unknown.
    NoTarget,
    /// The verdict names a grant but no carrier record from its device names that grant and commit:
    /// a verdict's own `grant=` slot is a claim the candidate's code could have written, so only the
    /// trusted carrier's record, written after the recipe exits, makes it a carried verdict.
    NoCarrierRecord,
    /// A carrier record names the grant and commit but disagrees with the verdict on a field.
    CarrierRecordMismatch,
    /// The carrier record says the gate machinery that ran (runner, recipe scripts, gate policy)
    /// was the candidate's own tree, not the trusted execution root.
    CandidateMachinery,
    /// The carrier observed a non-zero exit from the run the verdict answers.
    CarrierExitNonzero,
}

impl AdmitReason {
    fn admits(self) -> bool {
        matches!(
            self,
            AdmitReason::OwnDevice | AdmitReason::StewardDevice | AdmitReason::Granted
        )
    }
}

/// The answer, as `--json` prints it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdmitDecision {
    pub admit: bool,
    pub reason: AdmitReason,
    pub grant: Option<String>,
    pub clause: Option<String>,
    pub as_of: Option<String>,
    /// The failed check names when refused; empty when admitted.
    pub checks: Vec<String>,
}

impl AdmitDecision {
    fn new(reason: AdmitReason) -> Self {
        Self {
            admit: reason.admits(),
            reason,
            grant: None,
            clause: None,
            as_of: None,
            checks: Vec::new(),
        }
    }

    fn refused(reason: AdmitReason, check: &str) -> Self {
        let mut decision = Self::new(reason);
        decision.checks = vec![check.to_string()];
        decision
    }

    pub(crate) fn render(&self) {
        let reason = serde_json::to_value(self.reason)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_default();
        if self.admit {
            println!("admitted: {reason}");
        } else if self.checks.is_empty() {
            println!("refused: {reason}");
        } else {
            println!("refused: {reason} ({})", self.checks.join("; "));
        }
    }
}

/// Whose verdict is asked about.
#[derive(Debug, Clone, Copy)]
pub(crate) enum VerdictSource<'a> {
    Own,
    Device(&'a str),
}

/// One question, and the fold it is answered from.
pub(crate) struct AdmitRequest<'a> {
    pub project: &'a str,
    pub closure: &'a str,
    pub commit: &'a str,
    pub source: VerdictSource<'a>,
    /// This device's did, when it stands on its roster.
    pub me: Option<&'a str>,
    pub admits: &'a dyn Fn(&str) -> bool,
}

/// Answer one admission question from the flow log at `root` (the device's served store). Only an
/// unreadable flow log is an error; every decided refusal is an `Ok` answer.
pub(crate) fn admit_verdict(root: &Path, request: &AdmitRequest<'_>) -> FlowResult<AdmitDecision> {
    let records = super::grant::read_records(root)?;
    let source = match request.source {
        VerdictSource::Device(device) if Some(device) == request.me => VerdictSource::Own,
        source => source,
    };
    if let VerdictSource::Device(device) = source {
        if request.me.is_none() {
            return Ok(AdmitDecision::refused(
                AdmitReason::NotADevice,
                "this workspace stands on its roster",
            ));
        }
        if !(request.admits)(device) {
            return Ok(AdmitDecision::refused(
                AdmitReason::UnknownDevice,
                "the roster admits the verdict's device",
            ));
        }
    }
    let verdicts: Vec<&FlowEvent> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event) => Some(event),
            _ => None,
        })
        .filter(|event| is_matching_verdict(event, request))
        .filter(|event| match (source, via_device(event)) {
            (VerdictSource::Own, None) => true,
            (VerdictSource::Own, Some(via)) => Some(via) == request.me,
            (VerdictSource::Device(device), Some(via)) => via == device,
            (VerdictSource::Device(_), None) => false,
        })
        .collect();
    if verdicts.is_empty() {
        return Ok(AdmitDecision::refused(
            AdmitReason::NoVerdict,
            "a verdict from that device names the project, closure and commit",
        ));
    }
    let decisions: Vec<AdmitDecision> = verdicts
        .into_iter()
        .map(|verdict| decide(root, &records, request, source, verdict))
        .collect::<FlowResult<_>>()?;
    // Every matching verdict from that device must stand: a second record of the same closure and
    // commit under a void or outside its window is not outvoted by an earlier clean one.
    let refused = decisions.iter().position(|decision| !decision.admit);
    Ok(decisions
        .into_iter()
        .nth(refused.unwrap_or(0))
        .unwrap_or_else(|| AdmitDecision::new(AdmitReason::NoVerdict)))
}

fn is_matching_verdict(event: &FlowEvent, request: &AdmitRequest<'_>) -> bool {
    let once = |name: &str| one_slot(&event.classified_as, &format!("{ENV_SLOT_PREFIX}{name}="));
    one_slot(&event.classified_as, MEASURE_SLOT_PREFIX).as_deref() == Some(GATE_VERDICT_MEASURE)
        && one_slot(&event.classified_as, REASON_SLOT_PREFIX).as_deref() == Some("verdict")
        && once("project").as_deref() == Some(request.project)
        && once("closure").as_deref() == Some(request.closure)
        && once("commit").as_deref() == Some(request.commit)
}

fn env_values<'a>(event: &'a FlowEvent, name: &str) -> Vec<&'a str> {
    let prefix = format!("{ENV_SLOT_PREFIX}{name}=");
    event
        .classified_as
        .iter()
        .filter_map(|slot| slot.strip_prefix(prefix.as_str()))
        .collect()
}

fn decide(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    request: &AdmitRequest<'_>,
    source: VerdictSource<'_>,
    verdict: &FlowEvent,
) -> FlowResult<AdmitDecision> {
    let as_of = match env_values(verdict, "observedAt").as_slice() {
        [one] => DateTime::parse_from_rfc3339(one)
            .ok()
            .map(|time| time.with_timezone(&Utc)),
        _ => None,
    };
    let stamp = |mut decision: AdmitDecision| {
        decision.as_of = as_of.map(|time| time.to_rfc3339_opts(SecondsFormat::AutoSi, true));
        decision
    };
    let grants = env_values(verdict, "grant");
    let refuse = |reason, checks: &[&str]| {
        let mut decision = AdmitDecision::new(reason);
        decision.checks = checks.iter().map(|check| (*check).to_string()).collect();
        decision
    };
    let raw = match grants.as_slice() {
        [] if env_values(verdict, "carry").is_empty() => {
            return Ok(stamp(AdmitDecision::new(match source {
                VerdictSource::Own => AdmitReason::OwnDevice,
                VerdictSource::Device(_) => AdmitReason::StewardDevice,
            })));
        }
        [] => {
            return Ok(stamp(refuse(
                AdmitReason::NoGrant,
                &["carried verdict names its grant"],
            )))
        }
        [one] => *one,
        _ => {
            return Ok(stamp(refuse(
                AdmitReason::GrantNotVerified,
                &["verdict names one grant"],
            )))
        }
    };
    let Ok(grant) = raw.parse::<Cid>() else {
        return Ok(stamp(refuse(
            AdmitReason::GrantNotVerified,
            &["verdict's grant is a content identifier"],
        )));
    };
    let named = |mut decision: AdmitDecision| {
        decision.grant = Some(grant.to_string());
        stamp(decision)
    };
    let Some(as_of) = as_of else {
        return Ok(named(AdmitDecision::refused(
            AdmitReason::NoRecordedTime,
            "verdict carries one RFC3339 observedAt",
        )));
    };
    if grant_is_voided(records, &grant) {
        return Ok(named(refuse(
            AdmitReason::Voided,
            &["no void names the Commitment"],
        )));
    }
    let local = records
        .iter()
        .any(|(cid, record)| cid == &grant && matches!(record, FlowRecord::Commitment(_)));
    let folded = match source {
        VerdictSource::Device(device) if !local => folded_reading(records, &grant, device, as_of),
        _ => None,
    };
    if !local && folded.is_none() {
        return Ok(named(AdmitDecision::refused(
            AdmitReason::NoGrant,
            "the grant has a Commitment here or a Cite folded from the verdict's device",
        )));
    }
    match carrier_record_for(records, request, source, &grant, verdict) {
        CarrierMatch::Matches => {}
        CarrierMatch::None => {
            return Ok(named(refuse(
                AdmitReason::NoCarrierRecord,
                &["a carrier record names the grant and commit"],
            )))
        }
        CarrierMatch::Mismatch(fields) => {
            let mut decision = AdmitDecision::new(AdmitReason::CarrierRecordMismatch);
            decision.checks = fields;
            return Ok(named(decision));
        }
        CarrierMatch::CandidateMachinery => {
            return Ok(named(refuse(
                AdmitReason::CandidateMachinery,
                &["the carried gate ran the execution root's machinery"],
            )))
        }
        CarrierMatch::ExitNonzero(status) => {
            let mut decision = AdmitDecision::new(AdmitReason::CarrierExitNonzero);
            decision.checks = vec![format!(
                "the carrier observed a zero exit (it observed {status})"
            )];
            return Ok(named(decision));
        }
    }
    let reading = match folded {
        Some(reading) => reading,
        None => local_reading(root, records, &grant, as_of, source)?,
    };
    let mut failures = reading.failures;
    coverage(records, request, &reading.covered, &mut failures);
    let mut decision = AdmitDecision::new(failures.reason());
    decision.clause = reading.clause;
    decision.checks = failures.names();
    Ok(named(decision))
}

/// What a grant reading established: its failed checks and the coverage it states.
struct Reading {
    failures: Failures,
    covered: Coverage,
    clause: Option<String>,
}

#[derive(Default)]
struct Coverage {
    projects: Vec<String>,
    refs: Vec<String>,
}

/// Failed checks by the reason they lead to; the reason is chosen by a fixed priority so a grant
/// that both fails verification and sits outside its window is reported as not verified.
#[derive(Default)]
struct Failures(Vec<(String, Class)>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Target,
    Verify,
    NoTarget,
    Window,
}

impl Failures {
    fn push(&mut self, check: impl Into<String>, class: Class) {
        self.0.push((check.into(), class));
    }

    fn reason(&self) -> AdmitReason {
        let has = |class| self.0.iter().any(|(_, found)| *found == class);
        if has(Class::Target) {
            AdmitReason::TargetRefused
        } else if has(Class::Verify) {
            AdmitReason::GrantNotVerified
        } else if has(Class::NoTarget) {
            AdmitReason::NoTarget
        } else if has(Class::Window) {
            AdmitReason::OutsideWindow
        } else {
            AdmitReason::Granted
        }
    }

    fn names(&self) -> Vec<String> {
        self.0.iter().map(|(check, _)| check.clone()).collect()
    }
}

const WINDOW_CHECK: &str = "verdict was recorded inside the grant's window";

/// The full local audit, as of the verdict's recorded time.
fn local_reading(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    grant: &Cid,
    as_of: DateTime<Utc>,
    source: VerdictSource<'_>,
) -> FlowResult<Reading> {
    let verification = verify_commitment_as_of(root, records, grant, as_of)?;
    let mut failures = Failures::default();
    for check in verification.checks.iter().filter(|check| !check.passed) {
        let class = match check.check {
            "clause refs exclude dev and main" => Class::Target,
            "grant has not expired" => Class::Window,
            _ => Class::Verify,
        };
        failures.push(check.check, class);
    }
    let commitment = records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Commitment(commitment) if cid == grant => Some(commitment),
        _ => None,
    });
    let mut covered = Coverage::default();
    if let Some(commitment) = commitment {
        let slots = &commitment.resource_spec.classified_as;
        covered.projects = prefixed(slots, PROJECT_PREFIX);
        covered.refs = prefixed(slots, REF_PREFIX);
        match commitment
            .valid_from
            .as_deref()
            .and_then(|time| DateTime::parse_from_rfc3339(time).ok())
        {
            Some(from) if from.with_timezone(&Utc) <= as_of => {}
            Some(_) => failures.push(WINDOW_CHECK, Class::Window),
            None => failures.push("grant validFrom parses", Class::Verify),
        }
        if let VerdictSource::Device(device) = source {
            if one_slot(slots, RUNNER_PREFIX).as_deref() != Some(device) {
                failures.push("grant runner is the verdict's device", Class::Verify);
            }
        }
    }
    Ok(Reading {
        failures,
        covered,
        clause: verification.clause,
    })
}

/// Every value a grant Cite states, projects and refs as sorted lists, so two Cites of one grant
/// can be compared whole.
type CiteStatement<'a> = [Vec<&'a str>; 7];

fn cite_statement(event: &FlowEvent) -> CiteStatement<'_> {
    let mut projects = env_values(event, "project");
    let mut refs = env_values(event, "ref");
    projects.sort_unstable();
    refs.sort_unstable();
    [
        env_values(event, "grant"),
        env_values(event, "runner"),
        projects,
        refs,
        env_values(event, "valid_from"),
        env_values(event, "valid_until"),
        env_values(event, "words"),
    ]
}

/// The grant `Cite` folded from the verdict's own device, read where the Commitment is absent.
/// `None` when that device's fold carries no grant Cite for this Commitment.
fn folded_reading(
    records: &[(Cid, FlowRecord)],
    grant: &Cid,
    device: &str,
    as_of: DateTime<Utc>,
) -> Option<Reading> {
    let kind = format!("{REASON_SLOT_PREFIX}{GRANT_KIND}");
    let cites: Vec<&FlowEvent> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event) => Some(event),
            _ => None,
        })
        .filter(|event| {
            event.action == ReaVerb::Cite
                && &event.resource == grant
                && event.classified_as.contains(&kind)
                && via_device(event) == Some(device)
                && env_values(event, "void").is_empty()
        })
        .collect();
    let first = *cites.first()?;
    let mut failures = Failures::default();
    if cites
        .iter()
        .any(|cite| cite_statement(cite) != cite_statement(first))
    {
        failures.push("one grant Cite names the Commitment", Class::Verify);
    }
    let grant_text = grant.to_string();
    if env_values(first, "grant").as_slice() != [grant_text.as_str()] {
        failures.push("grant Cite names its Commitment", Class::Verify);
    }
    if env_values(first, "runner").as_slice() != [device] {
        failures.push("grant runner is the verdict's device", Class::Verify);
    }
    let words = match env_values(first, "words").as_slice() {
        [one] if one.parse::<Cid>().is_ok() => Some((*one).to_string()),
        _ => {
            failures.push("words clause is named", Class::Verify);
            None
        }
    };
    let time = |name: &str| match env_values(first, name).as_slice() {
        [one] => DateTime::parse_from_rfc3339(one)
            .ok()
            .map(|time| time.with_timezone(&Utc)),
        _ => None,
    };
    match (time("valid_from"), time("valid_until")) {
        (Some(from), Some(until)) => {
            let span = until - from;
            if span < TimeDelta::zero() || span > TimeDelta::hours(24) {
                failures.push(
                    "validity is at most 24 hours after validFrom",
                    Class::Verify,
                );
            }
            if as_of < from || as_of >= until {
                failures.push(WINDOW_CHECK, Class::Window);
            }
        }
        _ => failures.push("grant validity parses", Class::Verify),
    }
    let covered = Coverage {
        projects: env_values(first, "project")
            .into_iter()
            .map(str::to_string)
            .collect(),
        refs: env_values(first, "ref")
            .into_iter()
            .map(str::to_string)
            .collect(),
    };
    Some(Reading {
        failures,
        covered,
        clause: words,
    })
}

/// The grant must cover the project and the ref of the miss the verdict answers, and neither its
/// refs nor that ref may name a shared branch.
fn coverage(
    records: &[(Cid, FlowRecord)],
    request: &AdmitRequest<'_>,
    covered: &Coverage,
    failures: &mut Failures,
) {
    if covered.refs.iter().any(|pattern| {
        SHARED_BRANCHES
            .iter()
            .any(|branch| glob_matches(pattern, branch))
    }) {
        failures.push("grant refs exclude dev and main", Class::Target);
    }
    if !(covered.projects == ["*"] || covered.projects.iter().any(|p| p == request.project)) {
        failures.push("grant covers the project", Class::Verify);
    }
    let refs = misses::miss_refs(
        records,
        request.admits,
        request.me,
        request.project,
        request.closure,
        request.commit,
    );
    if refs.is_empty() {
        failures.push("a miss names the commit's ref", Class::NoTarget);
        return;
    }
    let branches: Vec<&str> = refs
        .iter()
        .map(|git_ref| git_ref.strip_prefix(HEADS_PREFIX).unwrap_or(git_ref))
        .collect();
    if branches
        .iter()
        .any(|branch| SHARED_BRANCHES.contains(branch))
    {
        failures.push("the miss's ref is not dev or main", Class::Target);
    }
    if !branches.iter().all(|branch| {
        covered
            .refs
            .iter()
            .any(|pattern| glob_matches(pattern, branch))
    }) {
        failures.push("grant covers the miss's ref", Class::Verify);
    }
}

fn prefixed(slots: &[String], prefix: &str) -> Vec<String> {
    slots
        .iter()
        .filter_map(|slot| slot.strip_prefix(prefix).map(str::to_string))
        .collect()
}

/// The carrier's own record of one carried run: the record a lander requires before it admits a
/// verdict under a grant, since everything the verdict says was written by code the candidate
/// supplied.
///
/// **The producer contract (slice 3 writes it; nothing writes it today).** After the recipe
/// exits, the trusted carrier appends one `Cite` on the carry claim's Commitment through the
/// landing module's one event builder, as the carry claim and the grant `Cite` are written:
/// classified `dev-landing:carried`, `reason:carried`, `measure:dev-landing@1`, and exactly one
/// each of `env:grant=<grant commitment cid>`, `env:project=`, `env:closure=`, `env:commit=`,
/// `env:attestationId=` (the attestation the verdict names; the commit is matched from the record
/// itself, never inferred from the attestation, whose signed body does not carry it),
/// `env:machinery=exec-root|candidate` (whose tree's gate machinery ran), `env:execRootCommit=`
/// (the trusted tree's commit, required when the machinery is `exec-root`) and `env:exitStatus=`
/// (the exit the carrier itself observed). It crosses as kind `carried` under `dev-landing@1`, so
/// a sibling reads it with the fold's `via:<runner>`, beside the verdict it vouches for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CarrierRecord {
    /// The carry claim's Commitment: the record's resource.
    pub carry: Cid,
    pub grant: String,
    pub project: String,
    pub closure: String,
    pub commit: String,
    pub attestation_id: String,
    pub machinery: Machinery,
    /// The recipe's exit as the carrier observed it, not as the candidate's recorder reported it.
    pub exit_status: i32,
    /// The fold's `via:` device; `None` for this device's own record.
    pub device: Option<String>,
}

pub(crate) const CARRIER_KIND: &str = "carried";

/// Whose gate machinery ran a carried gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Machinery {
    /// The trusted execution root at this commit.
    ExecRoot(String),
    /// The candidate's own tree.
    Candidate,
}

impl CarrierRecord {
    /// One carrier record, or `None` when the event is not one or is inconsistent with itself (a
    /// slot missing or given twice never lets one value stand).
    pub(crate) fn parse(event: &FlowEvent) -> Option<Self> {
        let slots = &event.classified_as;
        if event.action != ReaVerb::Cite
            || one_slot(slots, MEASURE_SLOT_PREFIX).as_deref() != Some("dev-landing@1")
            || one_slot(slots, REASON_SLOT_PREFIX).as_deref() != Some(CARRIER_KIND)
        {
            return None;
        }
        let once = |name: &str| match env_values(event, name).as_slice() {
            [one] if !one.is_empty() => Some((*one).to_string()),
            _ => None,
        };
        Some(Self {
            carry: event.resource,
            grant: once("grant")?,
            project: once("project")?,
            closure: once("closure")?,
            commit: once("commit")?,
            attestation_id: once("attestationId")?,
            machinery: match (
                once("machinery")?.as_str(),
                env_values(event, "execRootCommit").as_slice(),
            ) {
                ("exec-root", [commit]) if is_commit_id(commit) => {
                    Machinery::ExecRoot((*commit).to_string())
                }
                ("candidate", []) => Machinery::Candidate,
                ("candidate", [commit]) if is_commit_id(commit) => Machinery::Candidate,
                _ => return None,
            },
            exit_status: once("exitStatus")?.parse().ok()?,
            device: via_device(event).map(str::to_string),
        })
    }
}

/// Every carrier record in the fold, in flow order.
pub(crate) fn carrier_records(records: &[(Cid, FlowRecord)]) -> Vec<CarrierRecord> {
    records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event) => CarrierRecord::parse(event),
            _ => None,
        })
        .collect()
}

/// A full Git object id (SHA-1 or SHA-256), lowercase hex.
fn is_commit_id(raw: &str) -> bool {
    matches!(raw.len(), 40 | 64)
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

enum CarrierMatch {
    Matches,
    None,
    /// The fields the closest record disagrees on.
    Mismatch(Vec<String>),
    CandidateMachinery,
    ExitNonzero(i32),
}

/// The verdict's device's carrier records naming this grant and commit, and whether one agrees
/// with the verdict on every field it states.
fn carrier_record_for(
    records: &[(Cid, FlowRecord)],
    request: &AdmitRequest<'_>,
    source: VerdictSource<'_>,
    grant: &Cid,
    verdict: &FlowEvent,
) -> CarrierMatch {
    let grant = grant.to_string();
    let candidates: Vec<CarrierRecord> = carrier_records(records)
        .into_iter()
        .filter(|record| match (source, record.device.as_deref()) {
            (VerdictSource::Own, None) => true,
            (VerdictSource::Own, Some(via)) => Some(via) == request.me,
            (VerdictSource::Device(device), Some(via)) => via == device,
            (VerdictSource::Device(_), None) => false,
        })
        .filter(|record| record.grant == grant && record.commit == request.commit)
        .collect();
    if candidates.is_empty() {
        return CarrierMatch::None;
    }
    let stated = |name: &str| match env_values(verdict, name).as_slice() {
        [one] => Some((*one).to_string()),
        _ => None,
    };
    let carry = stated("carry");
    let attestation = stated("attestationId");
    let success = stated("success");
    let mut closest: Option<Vec<String>> = None;
    let mut agreeing = None;
    for record in &candidates {
        let mut differs = Vec::new();
        if record.project != request.project {
            differs.push("carrier record names the verdict's project".to_string());
        }
        if record.closure != request.closure {
            differs.push("carrier record names the verdict's closure".to_string());
        }
        if attestation.as_deref() != Some(record.attestation_id.as_str()) {
            differs.push("carrier record names the verdict's attestationId".to_string());
        }
        if carry
            .as_deref()
            .is_some_and(|carry| carry != record.carry.to_string())
        {
            differs.push("carrier record is on the verdict's carry claim".to_string());
        }
        if differs.is_empty() {
            agreeing = Some(record);
            break;
        }
        if closest
            .as_ref()
            .is_none_or(|best| differs.len() < best.len())
        {
            closest = Some(differs);
        }
    }
    let Some(record) = agreeing else {
        return CarrierMatch::Mismatch(closest.unwrap_or_default());
    };
    if record.machinery == Machinery::Candidate {
        return CarrierMatch::CandidateMachinery;
    }
    if record.exit_status != 0 {
        return CarrierMatch::ExitNonzero(record.exit_status);
    }
    if success.as_deref() != Some("true") {
        return CarrierMatch::Mismatch(vec![
            "the verdict's success agrees with the carrier's zero exit".to_string(),
        ]);
    }
    CarrierMatch::Matches
}
