//! `epr flow carry admit-verdict`: may a lander reuse a gate verdict some device recorded for
//! (project, closure, commit)? One closed answer, and nothing written under any outcome. It exits 0
//! only when it admits, 1 on a decided refusal (the JSON answer still prints), and 2 on a usage
//! error or an unreadable flow log. A grant-checked carrier record still exits 1 until the JS lander
//! independently verifies its execution root, so a caller that reads only the exit status admits nothing it
//! should not.
//!
//! A verdict that is not carried is admitted as today's reuse admits it: this device's own, or a
//! device the roster admits as the steward's (the same `DeviceFold` admission `epr peer verdicts`
//! and the carry claim read). Whether a verdict is carried is decided from records the verdict's
//! recorder did not write as well as from its own slots: a carry claim, or a carrier record, from
//! that device naming this commit and closure makes it carried even when the verdict names no
//! grant, so a recorder that omits `env:grant` does not escape the grant path.
//!
//! A carried verdict is judged under its grant (`env:grant`, or the one grant its carrier records
//! name) only beside a [`carrier::CarrierRecord`] from the same device that agrees with it (the
//! closure and the attestation's `inputsHash`, its `observedAt` as the attestation's `builtAt` to
//! the second, its `agentId` when it states one), says the trusted machinery ran and saw a zero
//! exit, and does not say the carrier stopped the run (`env:stopped`, refused `carrier-stopped`).
//! A stopped record refuses only the verdict it pairs with, never another run's; how a verdict
//! pairs with one record among several is in [`carrier`]. The grant is judged **as of the record's
//! `exitedAt`**, the carrier's own clock, never the verdict's self-stated `observedAt`, which must
//! not be later than it. An expiry or a revocation after that time is a lawful end and leaves the
//! verdict admissible; any void refuses every verdict under the grant, before or after it.
//!
//! The carrier record is a statement by the runner device's trusted carrier, written to the same
//! log the recipe's user can append to. It binds a verdict to an observed exit and a recomputed
//! closure; it is NOT a boundary against code that runs with the device user's rights. That
//! boundary is the recipe's envelope. `flow carry record` supplies the record. When its grant
//! checks pass, this command returns the bound execution root for independent verification by
//! the lander. A missing record or grant still refuses the verdict.
//!
//! Carried-ness is per (project, closure, commit). A verdict for anything other than the carried
//! closure (another gate at the same commit, or another commit) carries no claim and no record,
//! so it is indistinguishable from the device's own and is admitted as `own-device` or
//! `steward-device`: today's behaviour, and the accepted same-user residual. A void from any
//! admitted device denies a grant, and so does a `grant-end` ([`super::grant_end`]) for a run that did
//! not exit before it, while `revoked_at` counts only from the grant's own recording device: all only
//! deny, and the asymmetry is deliberate.
//!
//! `--carry <claim>` asks about one carried run of a measurement: only the verdicts and carrier
//! records that name that claim are read, so an earlier run of the same commit neither refuses nor
//! answers for it. Voids, revocation, window and coverage are judged as before. It is refused for a
//! gate, whose every verdict must stand.
//!
//! Two grant readings. On the device whose flow log holds the grant Commitment, the full local
//! audit runs as of `exitedAt` (`verify_commitment_as_of`). On any other device the Commitment and
//! its clause are absent by design, so the reading is the grant `Cite` folded from the verdict's
//! own device. The Cite is not the grant (its CID cannot be recomputed from it): it is read as
//! that device's fold-authenticated statement of the grant's coverage, window and, when it carries
//! one, its revocation time (`env:revoked_at`), never as the Commitment.

pub(crate) mod carrier;

use std::path::Path;

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord, ReaVerb};
use serde::Serialize;

use super::grant::{
    grant_is_voided, one_slot, verify_commitment_as_of, GrantCheckBasis, GRANT_KIND,
    PROJECT_PREFIX, REF_PREFIX, RUNNER_PREFIX,
};
use super::grant_end::ended_at;
use crate::covenant::glob_matches;
use crate::flow::misses;
use crate::flow::note::{ENV_SLOT_PREFIX, MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::{via_device, FlowResult};

pub(super) const GATE_VERDICT_MEASURE: &str = "gate-verdict@1";
pub(super) const SHARED_BRANCHES: [&str; 2] = ["dev", "main"];
pub(super) const HEADS_PREFIX: &str = "refs/heads/";

/// The closed set of answers. Two admit; every other one refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum AdmitReason {
    /// `--own`: this device's own verdict, naming no grant.
    OwnDevice,
    /// A device the roster admits as the steward's, its verdict naming no grant.
    StewardDevice,
    /// The record and grant agree. Only the lander can establish machinery equality against its dev.
    ExecRootUnverified,
    /// No verdict from that device matches the project, closure and commit.
    NoVerdict,
    /// `--device`, but this workspace stands on no roster, so it can admit no device.
    NotADevice,
    /// `--device` names a device this roster does not admit.
    UnknownDevice,
    /// A carried verdict names no grant, or names one this device can read no record of.
    NoGrant,
    /// A carried verdict carries no readable `observedAt` to hold against the carrier's exit.
    NoRecordedTime,
    /// The grant's records fail a check (named in `checks`).
    GrantNotVerified,
    /// The carrier's `exitedAt` is before the grant's `validFrom` or at or after its `validUntil`.
    OutsideWindow,
    /// A void names the grant: no verdict under it is admitted, before or after the void.
    Voided,
    /// The grant's refs, or the miss's ref, name a shared branch (`dev` or `main`).
    TargetRefused,
    /// No miss this device can read names the commit, so the ref the grant must cover is unknown.
    NoTarget,
    /// A carried verdict but no carrier record from its device names this commit and closure: a
    /// verdict's own slots are claims the candidate's code could have written, so only the trusted
    /// carrier's record, written after the recipe exits, makes it admissible under a grant.
    NoCarrierRecord,
    /// A carrier record names the grant and commit but disagrees with the verdict on a field.
    CarrierRecordMismatch,
    /// The carrier record says the gate machinery that ran (runner, recipe scripts, gate policy)
    /// was the candidate's own tree, not the trusted execution root.
    CandidateMachinery,
    /// The carrier observed a non-zero exit from the run the verdict answers.
    CarrierExitNonzero,
    /// A carrier record from that device names this commit and closure but a slot is missing,
    /// repeated or malformed.
    CarrierRecordMalformed,
    /// The verdict's `observedAt` is later than the carrier's `exitedAt`: a verdict cannot be
    /// recorded after the run that produced it ended. Equal times are allowed; no skew is.
    VerdictAfterCarrierExit,
    /// Trusted records say the verdict was carried, but neither it nor its carrier records name a
    /// grant.
    CarriedWithoutGrant,
    /// The carrier record says the carrier itself stopped the run this verdict came from (it
    /// yielded, was switched off, hit a deadline or lost supervision): such a run never admits.
    CarrierStopped,
    /// The carrier record says the carrier ended the run this verdict came from without publishing
    /// its verdict (no usable stage, a failed end check, or a failed publication): such a run
    /// never admits, whatever its exit.
    CarrierNotPublished,
    /// The grant was taken back at or before the carrier's `exitedAt`: by a `grant-end` of any
    /// device, by the grant Cite's `env:revoked_at` on a sibling, or by a revocation clause on the
    /// recording device.
    GrantRevoked,
}

impl AdmitReason {
    fn admits(self) -> bool {
        matches!(self, AdmitReason::OwnDevice | AdmitReason::StewardDevice)
    }
}

/// One grant-checked carrier record awaiting comparison against the lander's committed machinery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExecRootCheck {
    project: String,
    closure: String,
    commit: String,
    exec_root_commit: String,
    device: Option<String>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exec_root: Option<ExecRootCheck>,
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
            exec_root: None,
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
        } else if let (AdmitReason::ExecRootUnverified, Some(exec_root)) =
            (self.reason, &self.exec_root)
        {
            // Not a failed check: every grant check passed, and what remains (machinery equality
            // against the execution root) only the lander can establish.
            println!(
                "refused: {reason} (every grant check passed; the lander verifies execution root {})",
                exec_root.exec_root_commit
            );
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
    /// The one carry claim asked about, or every run when absent.
    pub carry: Option<&'a str>,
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
    if let Some(refused) = decisions
        .iter()
        .find(|answer| !answer.admit && answer.exec_root.is_none())
    {
        return Ok(refused.clone());
    }
    let mut pending = decisions.iter().filter(|answer| answer.exec_root.is_some());
    if let Some(first) = pending.next() {
        if pending.any(|other| other.exec_root != first.exec_root) {
            return Ok(AdmitDecision::refused(
                AdmitReason::CarrierRecordMismatch,
                "matching verdicts agree on execRootCommit",
            ));
        }
        return Ok(first.clone());
    }
    Ok(decisions
        .into_iter()
        .next()
        .unwrap_or_else(|| AdmitDecision::new(AdmitReason::NoVerdict)))
}

fn is_matching_verdict(event: &FlowEvent, request: &AdmitRequest<'_>) -> bool {
    let once = |name: &str| one_slot(&event.classified_as, &format!("{ENV_SLOT_PREFIX}{name}="));
    one_slot(&event.classified_as, MEASURE_SLOT_PREFIX).as_deref() == Some(GATE_VERDICT_MEASURE)
        && one_slot(&event.classified_as, REASON_SLOT_PREFIX).as_deref() == Some("verdict")
        && once("project").as_deref() == Some(request.project)
        && once("closure").as_deref() == Some(request.closure)
        && once("commit").as_deref() == Some(request.commit)
        && request
            .carry
            .is_none_or(|carry| once("carry").as_deref() == Some(carry))
}

pub(super) fn env_values<'a>(event: &'a FlowEvent, name: &str) -> Vec<&'a str> {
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
    let observed = match env_values(verdict, "observedAt").as_slice() {
        [one] => DateTime::parse_from_rfc3339(one)
            .ok()
            .map(|time| time.with_timezone(&Utc)),
        _ => None,
    };
    let refuse = |reason, checks: &[&str]| {
        let mut decision = AdmitDecision::new(reason);
        decision.checks = checks.iter().map(|check| (*check).to_string()).collect();
        decision
    };
    let scan = carrier::scan(records, request, source);
    let claimed = super::carried_by(
        records,
        request.admits,
        request.me,
        match source {
            VerdictSource::Own => None,
            VerdictSource::Device(device) => Some(device),
        },
        request.project,
        request.closure,
        request.commit,
    );
    let trusted_carried = claimed || !scan.records.is_empty() || !scan.malformed.is_empty();
    let grant = match env_values(verdict, "grant").as_slice() {
        [] => {
            let says_carried = !env_values(verdict, "carry").is_empty();
            if !trusted_carried && !says_carried {
                let mut decision = AdmitDecision::new(match source {
                    VerdictSource::Own => AdmitReason::OwnDevice,
                    VerdictSource::Device(_) => AdmitReason::StewardDevice,
                });
                decision.as_of = observed.map(stamp);
                return Ok(decision);
            }
            if !trusted_carried {
                return Ok(refuse(
                    AdmitReason::NoGrant,
                    &["carried verdict names its grant"],
                ));
            }
            if let Some(why) = scan.malformed.first() {
                return Ok(refuse(AdmitReason::CarrierRecordMalformed, &[why]));
            }
            match carrier::record_grant(&scan) {
                Ok(Some(grant)) => grant,
                Ok(None) => {
                    return Ok(refuse(
                        AdmitReason::CarriedWithoutGrant,
                        &["a carried verdict, or its carrier record, names its grant"],
                    ))
                }
                Err(()) => {
                    return Ok(refuse(
                        AdmitReason::CarrierRecordMismatch,
                        &["carrier records name one grant"],
                    ))
                }
            }
        }
        [one] => match one.parse::<Cid>() {
            Ok(grant) => grant,
            Err(_) => {
                return Ok(refuse(
                    AdmitReason::GrantNotVerified,
                    &["verdict's grant is a content identifier"],
                ))
            }
        },
        _ => {
            return Ok(refuse(
                AdmitReason::GrantNotVerified,
                &["verdict names one grant"],
            ))
        }
    };
    let named = |mut decision: AdmitDecision| {
        decision.grant = Some(grant.to_string());
        decision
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
    if !local && !has_grant_cite(records, &grant, source) {
        return Ok(named(AdmitDecision::refused(
            AdmitReason::NoGrant,
            "the grant has a Commitment here or a Cite folded from the verdict's device",
        )));
    }
    if scan.records.is_empty() && scan.malformed.is_empty() {
        return Ok(named(refuse(
            AdmitReason::NoCarrierRecord,
            &["a carrier record names the commit and closure"],
        )));
    }
    if let Some(why) = scan.malformed.first() {
        return Ok(named(refuse(AdmitReason::CarrierRecordMalformed, &[why])));
    }
    let (exited_at, exec_root_commit) = match carrier::judge(&scan, &grant, verdict) {
        carrier::Judgement::Agrees(at, root) => (at, root),
        carrier::Judgement::None => {
            return Ok(named(refuse(
                AdmitReason::NoCarrierRecord,
                &["a carrier record names the commit and closure"],
            )))
        }
        carrier::Judgement::Mismatch(fields) => {
            let mut decision = AdmitDecision::new(AdmitReason::CarrierRecordMismatch);
            decision.checks = fields;
            return Ok(named(decision));
        }
        carrier::Judgement::CandidateMachinery => {
            return Ok(named(refuse(
                AdmitReason::CandidateMachinery,
                &["the carried gate ran the execution root's machinery"],
            )))
        }
        carrier::Judgement::Stopped(why) => {
            let mut decision = AdmitDecision::new(AdmitReason::CarrierStopped);
            decision.checks = vec![format!(
                "the carrier did not stop the run (it stopped: {})",
                why.word()
            )];
            return Ok(named(decision));
        }
        carrier::Judgement::NotPublished(why) => {
            let mut decision = AdmitDecision::new(AdmitReason::CarrierNotPublished);
            decision.checks = vec![format!(
                "the carrier published the run's verdict (it did not: {})",
                why.word()
            )];
            return Ok(named(decision));
        }
        carrier::Judgement::ExitNonzero(status) => {
            let mut decision = AdmitDecision::new(AdmitReason::CarrierExitNonzero);
            decision.checks = vec![format!(
                "the carrier observed a zero exit (it observed {status})"
            )];
            return Ok(named(decision));
        }
    };
    let as_of = exited_at;
    let dated = |mut decision: AdmitDecision| {
        decision.as_of = Some(stamp(as_of));
        named(decision)
    };
    let Some(observed) = observed else {
        return Ok(dated(AdmitDecision::refused(
            AdmitReason::NoRecordedTime,
            "verdict carries one RFC3339 observedAt",
        )));
    };
    if observed > exited_at {
        return Ok(dated(AdmitDecision::refused(
            AdmitReason::VerdictAfterCarrierExit,
            "the verdict's observedAt is not later than the carrier's exitedAt",
        )));
    }
    let folded = match (local, source) {
        (false, VerdictSource::Device(device)) => folded_reading(records, &grant, device, as_of),
        _ => None,
    };
    let reading = match folded {
        Some(reading) => reading,
        None if local => local_reading(root, records, &grant, as_of, source)?,
        None => {
            return Ok(dated(AdmitDecision::refused(
                AdmitReason::NoGrant,
                "the grant has a Commitment here or a Cite folded from the verdict's device",
            )))
        }
    };
    let mut failures = reading.failures;
    coverage(records, request, &reading.covered, &mut failures);
    let mut decision = AdmitDecision::new(failures.reason());
    if decision.reason == AdmitReason::ExecRootUnverified {
        decision.exec_root = Some(ExecRootCheck {
            project: request.project.into(),
            closure: request.closure.into(),
            commit: request.commit.into(),
            exec_root_commit,
            device: match request.source {
                VerdictSource::Own => None,
                VerdictSource::Device(device) => Some(device.into()),
            },
        });
    }
    decision.clause = reading.clause;
    decision.checks = failures.names();
    Ok(dated(decision))
}

pub(super) fn stamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

/// Whether the verdict's device folded any grant Cite stating this grant.
fn has_grant_cite(records: &[(Cid, FlowRecord)], grant: &Cid, source: VerdictSource<'_>) -> bool {
    let VerdictSource::Device(device) = source else {
        return false;
    };
    !statement_cites(records, grant, device).is_empty()
}

/// What a grant reading established: its failed checks and the coverage it states.
pub(super) struct Reading {
    pub(super) failures: Failures,
    pub(super) covered: Coverage,
    clause: Option<String>,
}

#[derive(Default)]
pub(super) struct Coverage {
    projects: Vec<String>,
    pub(super) refs: Vec<String>,
}

/// Failed checks by the reason they lead to; the reason is chosen by a fixed priority so a grant
/// that both fails verification and sits outside its window is reported as not verified.
#[derive(Default)]
pub(super) struct Failures(Vec<(String, Class)>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    Target,
    Verify,
    Revoked,
    NoTarget,
    Window,
}

impl Failures {
    fn push(&mut self, check: impl Into<String>, class: Class) {
        self.0.push((check.into(), class));
    }

    pub(super) fn has(&self, class: Class) -> bool {
        self.0.iter().any(|(_, found)| *found == class)
    }

    fn reason(&self) -> AdmitReason {
        if self.has(Class::Target) {
            AdmitReason::TargetRefused
        } else if self.has(Class::Verify) {
            AdmitReason::GrantNotVerified
        } else if self.has(Class::Revoked) {
            AdmitReason::GrantRevoked
        } else if self.has(Class::NoTarget) {
            AdmitReason::NoTarget
        } else if self.has(Class::Window) {
            AdmitReason::OutsideWindow
        } else {
            AdmitReason::ExecRootUnverified
        }
    }

    pub(super) fn names(&self) -> Vec<String> {
        self.0.iter().map(|(check, _)| check.clone()).collect()
    }
}

pub(super) const WINDOW_CHECK: &str = "the carrier saw the run exit inside the grant's window";
const REVOKED_CHECK: &str = "the carrier saw the run exit before the grant was revoked";

/// The full local audit, as of the carrier's `exitedAt`.
///
/// What this reading touches beyond reads: the audit takes the device session store's shared lock
/// (device-runtime `envelope::Store::shared`), which creates an empty `sessions/.lock` beside the
/// device key and sets that directory's mode to 0700 when they are not already so. That is a
/// lock, not a record; any device that has opened a session already has it. The audit's standing
/// read would also create an empty actor log on a checkout with none, so the reading refuses
/// before the audit instead.
fn local_reading(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    grant: &Cid,
    as_of: DateTime<Utc>,
    source: VerdictSource<'_>,
) -> FlowResult<Reading> {
    let mut failures = Failures::default();
    if !crate::flow::plane::actors_present(root) {
        failures.push("this checkout has an actor log", Class::Verify);
        return Ok(Reading {
            failures,
            covered: Coverage::default(),
            clause: None,
        });
    }
    let verification = verify_commitment_as_of(root, records, grant, as_of)?;
    for check in verification.checks.iter().filter(|check| !check.passed) {
        let readable = check.basis == GrantCheckBasis::Content;
        let (name, class) = match check.check {
            "clause refs exclude dev and main" => (check.check, Class::Target),
            "grant has not expired" => (WINDOW_CHECK, Class::Window),
            "no revokesClause names the grant clause" if readable => {
                (REVOKED_CHECK, Class::Revoked)
            }
            name => (name, Class::Verify),
        };
        failures.push(name, class);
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

/// Every non-void grant Cite on this Commitment that `from` accepts by where it was recorded.
pub(super) fn grant_cites<'a>(
    records: &'a [(Cid, FlowRecord)],
    grant: &Cid,
    from: impl Fn(&FlowEvent) -> bool,
) -> Vec<&'a FlowEvent> {
    let kind = format!("{REASON_SLOT_PREFIX}{GRANT_KIND}");
    records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event) => Some(event),
            _ => None,
        })
        .filter(|event| {
            event.action == ReaVerb::Cite
                && &event.resource == grant
                && event.classified_as.contains(&kind)
                && from(event)
                && env_values(event, "void").is_empty()
        })
        .collect()
}

/// The grant Cites that state the grant (they carry `env:grant`); a Cite carrying only a
/// revocation time is read for that time alone.
fn statement_cites<'a>(
    records: &'a [(Cid, FlowRecord)],
    grant: &Cid,
    device: &str,
) -> Vec<&'a FlowEvent> {
    grant_cites(records, grant, |cite| via_device(cite) == Some(device))
        .into_iter()
        .filter(|cite| !env_values(cite, "grant").is_empty())
        .collect()
}

/// The grant `Cite` folded from the verdict's own device, read where the Commitment is absent.
/// `None` when that device's fold carries no grant Cite for this Commitment.
pub(super) fn folded_reading(
    records: &[(Cid, FlowRecord)],
    grant: &Cid,
    device: &str,
    as_of: DateTime<Utc>,
) -> Option<Reading> {
    let cites = statement_cites(records, grant, device);
    let first = *cites.first()?;
    let mut failures = Failures::default();
    let mut revoked = ended_at(records, grant);
    for raw in grant_cites(records, grant, |cite| via_device(cite) == Some(device))
        .into_iter()
        .flat_map(|cite| env_values(cite, "revoked_at"))
    {
        match DateTime::parse_from_rfc3339(raw) {
            Ok(at) => {
                let at = at.with_timezone(&Utc);
                revoked = Some(revoked.map_or(at, |earliest: DateTime<Utc>| earliest.min(at)));
            }
            Err(_) => failures.push("the grant's revoked_at is RFC3339", Class::Verify),
        }
    }
    if revoked.is_some_and(|at| as_of >= at) {
        failures.push(REVOKED_CHECK, Class::Revoked);
    }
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

/// The grant must cover the project, and its refs may not reach a shared branch.
pub(super) fn covers_project(project: &str, covered: &Coverage, failures: &mut Failures) {
    if covered.refs.iter().any(|pattern| {
        SHARED_BRANCHES
            .iter()
            .any(|branch| glob_matches(pattern, branch))
    }) {
        failures.push("grant refs exclude dev and main", Class::Target);
    }
    if !(covered.projects == ["*"] || covered.projects.iter().any(|p| p == project)) {
        failures.push("grant covers the project", Class::Verify);
    }
}

/// The grant must cover the project and the ref of the miss the verdict answers, and neither its
/// refs nor that ref may name a shared branch.
fn coverage(
    records: &[(Cid, FlowRecord)],
    request: &AdmitRequest<'_>,
    covered: &Coverage,
    failures: &mut Failures,
) {
    covers_project(request.project, covered, failures);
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
