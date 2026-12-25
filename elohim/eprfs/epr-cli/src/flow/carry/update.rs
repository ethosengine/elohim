//! `epr flow carry admit-update`: may a sibling device's tip move one ref on this device, now?
//!
//! A receiver asks this at push time, so everything is judged against current state: the roster
//! this device reads, the grant as of this moment, and the verdicts its own flow log holds. It
//! writes nothing. It exits 0 only when it admits, 1 on a decided refusal (the JSON answer still
//! prints), and 2 on a usage error, an unreadable flow log, or an unreadable peer head table (the
//! table names the log and roster to judge from, so without it another checkout's could answer).
//!
//! It is not `admit-verdict` with another name. That command judges a grant as of the carrier's
//! exit, because an expiry after the run is a lawful end for a verdict. A ref update has no such
//! earlier moment: an expired or revoked grant no longer moves anything.
//!
//! The checks run in a fixed order and the first that fails decides:
//!
//! 1. this workspace stands on its roster; no stop on peer landing stands ([`super::halt`]), and
//!    this device can tell: its head table names the served store, nothing an admitted device sent
//!    is known to be unreadable here, each admitted device that was heard has said that the root
//!    folded here is its latest (or is the exception below), and the log still holds
//!    this device's own records; and the roster admits the signer;
//! 2. the ref is a branch other than `dev` and `main`;
//! 3. nothing this device has heard ends the grant: no void names it, no grant `Cite` recorded here
//!    or folded from an admitted device says it is revoked by now, and, where this device holds the
//!    grant's Commitment, no revocation clause here names its words;
//! 4. the signer is another device, this device's view of it is complete (it refused and
//!    quarantined nothing of the signer's and has folded the last head of the signer's that reached
//!    it) both before and after the flow log is read, on the same channel root, and this device's
//!    clock has not gone back behind that fold;
//! 5. the signer's own folded grant `Cite` covers the project and the ref now;
//! 6. the project is a gate and not a measurement, and no verdict from this device or an admitted
//!    one is red for the commit under any project, or for the project and closure under any commit
//!    or none; a measurement's own verdict ([`is_measurement`]) counts for neither side;
//! 7. the signer itself recorded a green for exactly this project, closure and commit; every such
//!    green agrees with the signer's own carrier records for it, if there are any, and states a time
//!    no later than the exit they saw; and any derivation it carries holds and signs a full keyed
//!    pass for the same commit.
//!
//! An ambiguous record never admits: a verdict within check 6 that does not state its success
//! exactly once counts as red, a revocation time that does not parse refuses, and a green naming
//! more than one folding device counts as nobody's. A later green never outvotes a red.
//!
//! A signer equal to the receiver is refused: the question is about a sibling, this device's own
//! records name no folding device, and the head table has no entry for this device to be complete.
//!
//! An admission says `halts: "clear"`, and a caller requires it, so that an `epr` from before the stop
//! cannot stand in for this one. No refusal says it. `notHeard` names each admitted device that is
//! silent now, and `notAdmitted` each device in the head table that the roster does not admit; only a
//! silent signer refuses.
//!
//! What an admission does not say. This command refuses `dev` and `main` itself, and no live ref may
//! rely on this answer alone. `epr flow landing` moves `dev`. It has its own judge ([`super::landing`])
//! and shares with this one only the reading of a stop ([`no_halt_stands`]), the view of the signer
//! ([`signer_is_in_view`]) and the head table those two need. So each limit here says what it is for
//! `landing`: closed, not a question there, or open. Whether an open one is accepted is the steward's
//! to say before landing on `dev` is switched on, and this text does not say that it was.
//!
//! - A device whose own log lost a stop confirms no root while it can see the loss, so it stays in doubt
//!   here. It cannot see it when its head table was lost too, or once it has announced 1,024 more roots;
//!   then it confirms a root without the stop, and the stop is missed here. So can one of any device be
//!   after this device's own head table was lost or put back from an older copy. `landing`: open, the
//!   same reading ([`halt`]).
//! - A device that a person took out of the list of unconfirmed devices counts as confirmed and may
//!   never have answered. `landing`: open, the same reading.
//! - A stop pulled on a silent device is not known here until that device is next heard. `landing`: open.
//!   Only a silent lander refuses; every other silent device is named in `notHeard`.
//! - A signer that lost its head table and whose clock now reads earlier is not noticed by checks 3 to 7
//!   until it has announced further. The stop's check notices it at its first head. `landing`: closed.
//!   That check comes first there too, and a device in doubt refuses the landing whole. Until that head it
//!   is a device that is silent, as above.
//! - A log replaced by another that holds as many records from a device below the same offset reads as
//!   the same log until that device's root moves. `landing`: open. It takes an exchange by hand.
//! - A lost own log is found only while one of the last 1,024 announced roots names it. `landing`: open.
//! - The grant `Cite` is the signer's own statement, authenticated only by the channel it was folded
//!   from. A grant the signer states for itself, with no Commitment behind it, admits. `landing`: closed.
//!   [`super::landing_grant`] takes only its issuer's own record, the issuer is another device than the
//!   lander, and both are admitted now and at the commit the landing builds on.
//! - Where this device does hold the Commitment, only its revocation clauses are read. A `Cite` that
//!   states another runner, more projects or refs, or a later expiry than the Commitment grants is
//!   believed over it. `landing`: closed. [`super::landing_grant`] makes the Commitment again from the
//!   stated terms, and its CID must be the one the grant names.
//! - An untyped green (`basis: channel`) is the signer's statement in the same way, and a typed green
//!   whose typed slots were stripped reads as one. A valid derivation relabelled to another project
//!   or closure still reads as `computed`: nothing here binds the signed result to either. `landing`:
//!   closed. [`super::landing_gates`] counts only a signed pass, and only for the method and input that
//!   this device worked out for the gate itself, whatever the labels say. That the signing key is that
//!   device's is not shown there either.
//! - A covenant revocation reaches a sibling only as the `grant-end` recorded with it. Where that could
//!   not be written, or an older `epr` recorded the clause, only the device that holds the Commitment
//!   knows. `admit-verdict` has the same gap. `landing`: not a question. No covenant clause ends a
//!   landing grant, on any device.
//! - A carried green whose carrier wrote no record is not noticed; `admit-verdict` refuses it. `landing`:
//!   not a question. No carried pass counts there: [`super::landing_gates`] leaves out one that names a
//!   grant or a carry, and a result signed under a grant is no `computed` one.
//! - A carried green is held to its carrier's record and no further. The grant it was carried under
//!   need not be the one asked about, and nothing here asks whether that other grant is voided,
//!   revoked or expired, or covered the run. The `execRootCommit` the record names is verified by
//!   nobody: `admit-verdict` returns it for the lander to check, and this answer does not mention it.
//!   `landing`: not a question, for the same reason.
//! - Only carrier records under the green's own grant are held against it. A failed run the signer's
//!   carrier recorded for the same candidate under another grant, or under none, does not refuse a
//!   green that agrees with its own record; a red verdict from that run does. `landing`: not a question
//!   for a pass, since none is carried. Open for a red: a red verdict of such a run counts, a carrier's
//!   record without one is not read.
//! - The signer's view is complete up to the last head of its that reached this device, which may be as
//!   old as the policy's `freshness_s`. A void, revocation or red since then is missed. `landing`: open,
//!   for an end or a red of the lander's.
//! - Of the other devices only what was heard is asked about. A void, revocation or red that a
//!   silent one recorded is not reported. `landing`: open, also for the issuer, whose `grant-end` may
//!   not have been heard. A grant for `dev` lasts a day at most, which bounds it.
//! - Only the ref's name is judged. Where that name is a symbolic ref in the receiving repository, the
//!   branch it points to is the one that moves, `dev` or `main` included, and this answer does not
//!   notice. A caller resolves and refuses symbolic refs itself before it moves anything. `landing`:
//!   closed in `landing-move.mjs`, which refuses one before Git locks the branch and again under that lock.
//! - The only clock is this device's. One set back is noticed only when it reads earlier than the
//!   last fold from the signer; one set forward is not noticed. `landing`: open. A grant's time and
//!   silence are read from the same clock.
//! - The answer is for the moment it is given. A contest, void or red recorded between it and the
//!   ref's move does not stop that one update. `landing`: closed for whatever is recorded or folded
//!   here, because the last judgement and the move run with the flow log locked, and the record says
//!   `moved-unlocked` when a move outlasted the lock. Open for a head that arrives after the last look at
//!   the head table.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use chrono::{DateTime, Utc};
use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord};
use serde::Serialize;

use super::admit::{
    carrier, covers_project, env_values, folded_reading, grant_cites, stamp, AdmitRequest, Class,
    Failures, VerdictSource, GATE_VERDICT_MEASURE, HEADS_PREFIX, SHARED_BRANCHES, WINDOW_CHECK,
};
use super::grant::{grant_is_voided, inspect_grant, one_slot, GrantCheckBasis};
use super::grant_end::ended_at;
use super::{halt, DeviceFold};
use crate::artifact::gate_produce::is_measure;
use crate::artifact::gate_use::drawable;
use crate::covenant::glob_matches;
use crate::flow::note::{MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::station_crossing::local_records;
use crate::flow::{flag_hint, intend, parse_global, FlowError, FlowResult, ADMIT_UPDATE_USAGE};
use crate::peer::signed_build::{self, SignedBuildClaim};
use crate::peer::verdict_derivation::{judge, DerivationClaim, VerifiedDerivation};

/// The closed set of answers. One admits; every other one refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum UpdateReason {
    /// Every check held.
    Admitted,
    /// This workspace stands on no roster, so it can admit no device.
    NotADevice,
    /// A stop on peer landing stands, whoever pulled it.
    LandingHalted,
    /// No stop is known, and something this device cannot read could be one.
    HaltViewUnknown,
    /// The roster does not admit the signer now, or the signer is this device itself.
    SignerNotAdmitted,
    /// This device refused or quarantined a record of the signer's, or has not folded the last
    /// head it heard the signer announce, so what the signer withdrew may be unknown.
    SignerViewIncomplete,
    /// This device's clock reads earlier than its last fold from the signer.
    ClockBehindFold,
    /// The ref is no branch, or the ref or the grant's refs reach `dev` or `main`.
    TargetRefused,
    /// The signer's fold carries no `Cite` stating the grant.
    GrantAbsent,
    /// A void names the grant.
    GrantVoided,
    /// The grant's statement fails a check or does not cover the project, or whether it is revoked
    /// cannot be read.
    GrantNotVerified,
    /// A record or a clause this device has heard revokes the grant.
    GrantRevoked,
    /// Now is before the grant's `validFrom`, or at or after its `validUntil`.
    GrantOutsideWindow,
    /// The grant does not cover the ref.
    GrantRefOutside,
    /// A verdict for this commit, or for this project and closure, is red or does not state its
    /// success once.
    CandidateRed,
    /// The signer recorded no green for exactly this project, closure and commit.
    CandidateUntested,
    /// The signer's own carrier records do not agree with its green, or the green states no one
    /// time at or before the exit they saw.
    CandidateDisputed,
    /// The signer's green carries a derivation that does not hold, or whose signed result is not a
    /// full keyed pass for the commit.
    CandidateVerdictRefused,
}

/// The grant audit's name for its reading of the revocation clauses.
const REVOCATION_AUDIT: &str = "no revokesClause names the grant clause";

/// What this device's own covenant clauses say of the grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ClauseReading {
    /// The grant's Commitment is not here, so no clause here is known to answer it.
    NotHeld,
    /// The Commitment is here and no revocation clause names its words.
    Standing,
    /// The Commitment is here and a revocation clause names its words.
    Revoked,
    /// The Commitment is here and its revocation clauses could not be read.
    Unreadable(String),
}

/// What the candidate's green rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Basis {
    /// The signer's statement, authenticated by the channel it was folded from.
    Channel,
    /// A signed derivation whose result is a full keyed pass for the commit, verified from the
    /// record. The project and closure are still the signer's statement: the signature covers a
    /// method and an input, and nothing here compares those with what this device would run.
    Computed,
}

/// One question, and the facts beside the flow log that it is answered with.
pub(crate) struct UpdateRequest<'a> {
    /// The device whose tip would move the ref.
    pub signer: &'a str,
    pub grant: &'a Cid,
    pub project: &'a str,
    pub closure: &'a str,
    pub commit: &'a str,
    pub git_ref: &'a str,
    /// This device's did, when it stands on its roster.
    pub me: Option<&'a str>,
    pub admits: &'a dyn Fn(&str) -> bool,
    /// When this device last folded the signer's head, unix milliseconds on this device's clock;
    /// `None` when its view of the signer is not complete.
    pub signer_folded_at: Option<u64>,
    /// The stops that stand, by the whole log. The `records` judged beside them lack the station
    /// envelopes, and a malformed stop can look like one.
    pub halts: &'a [halt::Halt],
    pub halt_view: &'a halt::View,
    pub clauses: ClauseReading,
    pub now: DateTime<Utc>,
}

/// The answer, as `--json` prints it: the question restated, so a caller can compare it with what
/// it asked.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateDecision {
    pub admit: bool,
    pub reason: UpdateReason,
    pub receiver: Option<String>,
    pub signer: String,
    pub grant: String,
    pub project: String,
    pub closure: String,
    pub commit: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub as_of: String,
    /// Absent (`null`) unless admitted.
    pub basis: Option<Basis>,
    /// The failed checks when refused; empty when admitted.
    pub checks: Vec<String>,
    /// `clear` on an admission, which no standing or unknown stop allows; absent on every refusal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub halts: Option<&'static str>,
    /// The admitted devices that are silent now, whose stops may not be known here.
    pub not_heard: Vec<halt::NotHeard>,
    /// The devices in the head table that the roster does not admit.
    pub not_admitted: Vec<String>,
}

impl UpdateDecision {
    fn render(&self) {
        let reason = serde_json::to_value(self.reason)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_default();
        if self.admit {
            println!("{reason}: {} to {}", self.commit, self.git_ref);
        } else {
            println!("refused: {reason} ({})", self.checks.join("; "));
        }
        halt::print_not_heard(&self.not_heard);
        halt::print_not_admitted(&self.not_admitted);
    }
}

/// Why the first failing check refused, and the checks that failed there.
pub(super) type Refusal = (UpdateReason, Vec<String>);

fn refusal(reason: UpdateReason, check: &str) -> Refusal {
    (reason, vec![check.to_string()])
}

/// Answer one update question from `records`, this device's flow log without its station
/// envelopes. Pure over its inputs.
pub(crate) fn admit_update(
    records: &[(Cid, FlowRecord)],
    request: &UpdateRequest<'_>,
) -> UpdateDecision {
    let (reason, basis, checks) = match decide(records, request) {
        Ok(basis) => (UpdateReason::Admitted, Some(basis), Vec::new()),
        Err((reason, checks)) => (reason, None, checks),
    };
    UpdateDecision {
        admit: basis.is_some(),
        reason,
        receiver: request.me.map(str::to_string),
        signer: request.signer.to_string(),
        grant: request.grant.to_string(),
        project: request.project.to_string(),
        closure: request.closure.to_string(),
        commit: request.commit.to_string(),
        git_ref: request.git_ref.to_string(),
        as_of: stamp(request.now),
        basis,
        checks,
        halts: basis.is_some().then_some("clear"),
        not_heard: request.halt_view.not_heard.clone(),
        not_admitted: request.halt_view.not_admitted.clone(),
    }
}

/// No stop on peer landing stands, and this device can tell. A known one is reported first.
pub(super) fn no_halt_stands(standing: &[halt::Halt], view: &halt::View) -> Result<(), Refusal> {
    if !standing.is_empty() {
        let checks = standing.iter().map(|halt| {
            format!(
                "a stop on peer landing stands: {} on {}: {}{}",
                halt.cid,
                halt::named(halt.device.as_deref()),
                halt.why,
                halt.why_not_lifted()
                    .map(|why| format!("; {why}"))
                    .unwrap_or_default()
            )
        });
        return Err((UpdateReason::LandingHalted, checks.collect()));
    }
    if !view.unknown.is_empty() {
        let checks = view.unknown.iter().map(|unknown| {
            format!(
                "it is not known whether a stop on peer landing stands ({}: {})",
                halt::named(unknown.device.as_deref()),
                unknown.cause
            )
        });
        return Err((UpdateReason::HaltViewUnknown, checks.collect()));
    }
    Ok(())
}

fn decide(records: &[(Cid, FlowRecord)], request: &UpdateRequest<'_>) -> Result<Basis, Refusal> {
    let Some(me) = request.me else {
        return Err(refusal(
            UpdateReason::NotADevice,
            "this workspace stands on its roster",
        ));
    };
    no_halt_stands(request.halts, request.halt_view)?;
    if !(request.admits)(request.signer) {
        return Err(refusal(
            UpdateReason::SignerNotAdmitted,
            "the roster admits the signer",
        ));
    }
    let Some(branch) = branch_name(request.git_ref) else {
        return Err(refusal(
            UpdateReason::TargetRefused,
            "the ref is refs/heads/<branch>",
        ));
    };
    // Without case: where branch names are files on a case-blind filesystem, `Dev` is `dev`.
    if SHARED_BRANCHES
        .iter()
        .any(|shared| shared.eq_ignore_ascii_case(branch))
    {
        return Err(refusal(
            UpdateReason::TargetRefused,
            "the ref is not dev or main",
        ));
    }
    grant_stands(records, request, me)?;
    signer_is_in_view(
        request.signer,
        me,
        request.signer_folded_at,
        request.halt_view,
        request.now,
    )?;
    grant_covers(records, request, branch)?;
    candidate_is_green(records, request, me)
}

/// Whether the event counts here: recorded by this device, or folded from it or an admitted one.
fn is_heard(event: &FlowEvent, request: &UpdateRequest<'_>, me: &str) -> bool {
    let devices = folding_devices(event);
    devices.is_empty()
        || devices
            .iter()
            .any(|&device| device == me || (request.admits)(device))
}

/// Nothing this device has heard ends the grant by now, whoever recorded it. Any `grant-end` refuses,
/// whatever time it states: an update is an act now, and the clock that wrote the end can be ahead.
fn grant_stands(
    records: &[(Cid, FlowRecord)],
    request: &UpdateRequest<'_>,
    me: &str,
) -> Result<(), Refusal> {
    if grant_is_voided(records, request.grant) {
        return Err(refusal(
            UpdateReason::GrantVoided,
            "no void names the grant",
        ));
    }
    let mut revoked =
        request.clauses == ClauseReading::Revoked || ended_at(records, request.grant).is_some();
    for raw in grant_cites(records, request.grant, |cite| is_heard(cite, request, me))
        .into_iter()
        .flat_map(|cite| env_values(cite, "revoked_at"))
    {
        let Ok(at) = DateTime::parse_from_rfc3339(raw) else {
            return Err(refusal(
                UpdateReason::GrantNotVerified,
                "the grant's revoked_at is RFC3339",
            ));
        };
        revoked |= request.now >= at.with_timezone(&Utc);
    }
    if revoked {
        return Err(refusal(
            UpdateReason::GrantRevoked,
            "the grant is not revoked at the time of this update",
        ));
    }
    if let ClauseReading::Unreadable(cause) = &request.clauses {
        return Err((
            UpdateReason::GrantNotVerified,
            vec![format!(
                "the grant's revocation clauses can be read ({cause})"
            )],
        ));
    }
    Ok(())
}

/// The signer is a sibling whose latest announced head this device has folded whole, by a clock
/// that has not gone back since, and it is not silent now.
pub(super) fn signer_is_in_view(
    signer: &str,
    me: &str,
    folded_at: Option<u64>,
    view: &halt::View,
    now: DateTime<Utc>,
) -> Result<(), Refusal> {
    if signer == me {
        return Err(refusal(
            UpdateReason::SignerNotAdmitted,
            "the signer is another device than the receiver",
        ));
    }
    let Some(folded_at) = folded_at else {
        return Err(refusal(
            UpdateReason::SignerViewIncomplete,
            "every record of the signer's latest announced head is folded here",
        ));
    };
    let clock_holds = u64::try_from(now.timestamp_millis()).is_ok_and(|now| now >= folded_at);
    if !clock_holds {
        return Err(refusal(
            UpdateReason::ClockBehindFold,
            "this device's clock is not behind its last fold from the signer",
        ));
    }
    if view.not_heard.iter().any(|silent| silent.device == signer) {
        return Err(refusal(
            UpdateReason::SignerViewIncomplete,
            "the signer is not silent: a head of its was folded here of late",
        ));
    }
    Ok(())
}

/// The branch `git_ref` names, when it is spelled plainly: `refs/heads/` and components of ASCII
/// letters, digits, `.`, `_`, `-` and `+`. Narrower than Git's own rule on purpose, so no spelling
/// reads as one branch here and another there.
fn branch_name(git_ref: &str) -> Option<&str> {
    let branch = git_ref.strip_prefix(HEADS_PREFIX)?;
    let plain = branch.split('/').all(|part| {
        !part.is_empty()
            && !part.starts_with(['.', '-'])
            && !part.ends_with('.')
            && !part.ends_with(".lock")
            && !part.contains("..")
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
    });
    plain.then_some(branch)
}

/// The signer's grant, read from its own folded `Cite` as of now.
fn grant_covers(
    records: &[(Cid, FlowRecord)],
    request: &UpdateRequest<'_>,
    branch: &str,
) -> Result<(), Refusal> {
    let Some(reading) = folded_reading(records, request.grant, request.signer, request.now) else {
        return Err(refusal(
            UpdateReason::GrantAbsent,
            "a Cite folded from the signer states the grant",
        ));
    };
    let mut failures = reading.failures;
    covers_project(request.project, &reading.covered, &mut failures);
    let ref_covered = reading
        .covered
        .refs
        .iter()
        .any(|pattern| glob_matches(pattern, branch));
    let Some(reason) = grant_refusal(&failures, ref_covered) else {
        return Ok(());
    };
    let mut checks: Vec<String> = failures.names().into_iter().map(as_of_now).collect();
    if !ref_covered {
        checks.push("the grant covers the ref".into());
    }
    Err((reason, checks))
}

/// The one reason a grant with these failures is refused for, by a fixed priority.
fn grant_refusal(failures: &Failures, ref_covered: bool) -> Option<UpdateReason> {
    [
        (Class::Target, UpdateReason::TargetRefused),
        (Class::Verify, UpdateReason::GrantNotVerified),
        // No reading used here records this class; were one to, it is a failed check.
        (Class::NoTarget, UpdateReason::GrantNotVerified),
        // `grant_stands` answers this first, from more devices than the shared reading hears.
        (Class::Revoked, UpdateReason::GrantRevoked),
        (Class::Window, UpdateReason::GrantOutsideWindow),
    ]
    .into_iter()
    .find_map(|(class, reason)| failures.has(class).then_some(reason))
    .or_else(|| (!ref_covered).then_some(UpdateReason::GrantRefOutside))
}

/// The shared reading words its window check for a carrier's exit; here the time is now.
fn as_of_now(check: String) -> String {
    if check == WINDOW_CHECK {
        "the time of this update is inside the grant's window".into()
    } else {
        check
    }
}

/// No red stands against the commit, and the signer's own green for it holds.
fn candidate_is_green(
    records: &[(Cid, FlowRecord)],
    request: &UpdateRequest<'_>,
    me: &str,
) -> Result<Basis, Refusal> {
    if is_measure(request.project) {
        return Err(refusal(
            UpdateReason::CandidateUntested,
            "the project is a gate, not a measurement",
        ));
    }
    let verdicts: Vec<&FlowEvent> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event) => Some(event),
            _ => None,
        })
        .filter(|event| {
            bears_on_candidate(event, request) && !is_measurement(event, &[request.closure], me)
        })
        .collect();
    if verdicts.iter().any(|&event| {
        is_heard(event, request, me) && env_values(event, "success").as_slice() != ["true"]
    }) {
        return Err(refusal(
            UpdateReason::CandidateRed,
            "every verdict heard for the commit, or the project and closure, states success once",
        ));
    }
    let mut basis = None;
    for event in verdicts
        .into_iter()
        .filter(|event| is_signers_green(event, request))
    {
        if let Some(cause) = carrier_dispute(records, request, event) {
            return Err((
                UpdateReason::CandidateDisputed,
                vec![format!(
                    "the signer's carrier records agree with its green ({cause})"
                )],
            ));
        }
        match judge(event, request.signer) {
            DerivationClaim::None => basis = basis.or(Some(Basis::Channel)),
            DerivationClaim::Verified(verified) => {
                basis = Some(computed_basis(request.commit, &verified)?);
            }
            DerivationClaim::Refused(cause) => {
                return Err((
                    UpdateReason::CandidateVerdictRefused,
                    vec![format!("the verdict's derivation holds ({cause})")],
                ))
            }
        }
    }
    basis.ok_or_else(|| {
        refusal(
            UpdateReason::CandidateUntested,
            "the signer recorded a green for the project, closure and commit",
        )
    })
}

/// What a verified derivation says of the commit, by the reading a recorded draw already makes:
/// a partial, unkeyed, failed or foreign-commit result is no test of the candidate.
fn computed_basis(commit: &str, verified: &VerifiedDerivation) -> Result<Basis, Refusal> {
    drawable(commit, verified)
        .map(|()| Basis::Computed)
        .map_err(|cause| {
            (
                UpdateReason::CandidateVerdictRefused,
                vec![format!(
                    "the signed result is a full keyed pass for the commit ({cause})"
                )],
            )
        })
}

/// Why the signer's own carrier records do not vouch for its green; `None` when they do, or when
/// there are none. Whatever `admit-verdict` finds wrong between a verdict and its carrier records,
/// its time against the carrier's exit included, is a dispute here. What that command asks beyond
/// the records is not asked: whether the green's own grant stands and covers the run, and whether
/// the execution root is the lander's.
fn carrier_dispute(
    records: &[(Cid, FlowRecord)],
    request: &UpdateRequest<'_>,
    green: &FlowEvent,
) -> Option<String> {
    let source = VerdictSource::Device(request.signer);
    let asked = AdmitRequest {
        project: request.project,
        closure: request.closure,
        commit: request.commit,
        source,
        carry: None,
        me: request.me,
        admits: request.admits,
    };
    let scan = carrier::scan(records, &asked, source);
    if let Some(why) = scan.malformed.first() {
        return Some(why.clone());
    }
    if scan.records.is_empty() {
        return None;
    }
    let grant = match env_values(green, "grant").as_slice() {
        [] => carrier::record_grant(&scan).ok().flatten(),
        [one] => one.parse::<Cid>().ok(),
        _ => None,
    };
    let Some(grant) = grant else {
        return Some("the green, or its carrier records, name one grant".into());
    };
    match carrier::judge(&scan, &grant, green) {
        carrier::Judgement::Agrees(exited_at, _) => time_dispute(green, exited_at),
        carrier::Judgement::None => Some("no record names the commit and closure".into()),
        carrier::Judgement::Mismatch(fields) => Some(fields.join("; ")),
        carrier::Judgement::CandidateMachinery => {
            Some("the candidate's own machinery ran the gate".into())
        }
        carrier::Judgement::ExitNonzero(status) => {
            Some(format!("the carrier observed exit {status}"))
        }
        carrier::Judgement::Stopped(why) => {
            Some(format!("the carrier stopped the run: {}", why.word()))
        }
        carrier::Judgement::NotPublished(why) => Some(format!(
            "the carrier did not publish the run's verdict: {}",
            why.word()
        )),
    }
}

/// Why the green's own time does not fit the exit its carrier saw; `None` when it does.
/// [`carrier::judge`] leaves this check to its caller, and reads a green with no one readable time
/// as agreeing.
fn time_dispute(green: &FlowEvent, exited_at: DateTime<Utc>) -> Option<String> {
    let observed = match env_values(green, "observedAt").as_slice() {
        [one] => DateTime::parse_from_rfc3339(one).ok(),
        _ => None,
    };
    let Some(observed) = observed else {
        return Some("the green carries one RFC3339 observedAt".into());
    };
    (observed.with_timezone(&Utc) > exited_at)
        .then(|| "the green's observedAt is not later than the carrier's exitedAt".into())
}

/// A gate verdict that names the commit under any project, or the project and closure under any
/// commit or none; in any slot, however many it carries.
fn bears_on_candidate(event: &FlowEvent, request: &UpdateRequest<'_>) -> bool {
    let names = |name: &str, value: &str| env_values(event, name).contains(&value);
    event
        .classified_as
        .iter()
        .any(|slot| slot.strip_prefix(MEASURE_SLOT_PREFIX) == Some(GATE_VERDICT_MEASURE))
        && (names("commit", request.commit)
            || (names("project", request.project) && names("closure", request.closure)))
}

/// A verdict of the measure class, which says nothing of whether the commit passes its gates.
///
/// Three things on the row must agree, and any doubt leaves it a gate verdict, so that a red still
/// refuses: its one `env:project` is exactly a name of the closed list
/// ([`crate::artifact::gate_produce::is_measure`]); it names none of the closures asked about,
/// which are gates'; and a signed build note, if it carries one, verifies, which binds the note's step
/// `gate:<project>`, closure, commit and success to the row. A label of any other kind is not read.
///
/// A red has no signed derivation, so a device that writes a wholly false measure row, note left
/// out, is believed. It gains nothing by that: it could as well have recorded no red.
pub(super) fn is_measurement(event: &FlowEvent, closures: &[&str], me: &str) -> bool {
    let named = matches!(env_values(event, "project").as_slice(), [one] if is_measure(one));
    let via = folding_devices(event).first().copied().unwrap_or(me);
    named
        && !env_values(event, "closure")
            .iter()
            .any(|closure| closures.contains(closure))
        && !matches!(
            signed_build::judge(event, via),
            SignedBuildClaim::Refused(_)
        )
}

/// A green folded from the signer alone, each of its naming slots stated exactly once.
fn is_signers_green(event: &FlowEvent, request: &UpdateRequest<'_>) -> bool {
    let states = |name: &str, value: &str| env_values(event, name).as_slice() == [value];
    folding_devices(event).as_slice() == [request.signer]
        && one_slot(&event.classified_as, MEASURE_SLOT_PREFIX).as_deref()
            == Some(GATE_VERDICT_MEASURE)
        && one_slot(&event.classified_as, REASON_SLOT_PREFIX).as_deref() == Some("verdict")
        && states("project", request.project)
        && states("closure", request.closure)
        && states("commit", request.commit)
        && states("success", "true")
}

/// Every device the event says it was folded from; none for this device's own record.
pub(super) fn folding_devices(event: &FlowEvent) -> Vec<&str> {
    eprfs_peer::slots(event)
        .filter_map(|slot| slot.strip_prefix(eprfs_peer::VIA_SLOT))
        .collect()
}

/// The options, each given exactly once.
struct Options<'a> {
    signer: &'a str,
    grant: Cid,
    project: &'a str,
    closure: &'a str,
    commit: &'a str,
    git_ref: &'a str,
}

fn usage_error(message: &str) -> FlowError {
    FlowError::InvalidArguments(format!("{message}\nusage: {ADMIT_UPDATE_USAGE}"))
}

impl<'a> Options<'a> {
    fn parse(args: &'a [String]) -> FlowResult<Self> {
        let flags = [
            "--device",
            "--grant",
            "--project",
            "--closure",
            "--commit",
            "--ref",
        ];
        let mut fields = BTreeMap::new();
        for pair in args.chunks(2) {
            let flag = pair[0].as_str();
            if !flags.contains(&flag) {
                return Err(usage_error(&format!(
                    "unknown admit-update argument `{flag}`{}",
                    flag_hint(flag, &flags)
                )));
            }
            let value = pair
                .get(1)
                .map(String::as_str)
                .filter(|value| !value.trim().is_empty() && !value.starts_with("--"))
                .ok_or_else(|| usage_error(&format!("{flag} needs a value")))?;
            if fields.insert(flag, value).is_some() {
                return Err(usage_error(&format!(
                    "admit-update accepts {flag} only once"
                )));
            }
        }
        let field = |flag: &str| {
            fields
                .get(flag)
                .copied()
                .ok_or_else(|| usage_error(&format!("admit-update needs {flag}")))
        };
        let grant = field("--grant")?;
        let grant = grant.parse::<Cid>().map_err(|_| {
            usage_error(&format!(
                "admit-update --grant `{grant}` is not a content identifier"
            ))
        })?;
        let commit = field("--commit")?;
        intend::validate_oid(commit, "--commit")?;
        Ok(Self {
            signer: field("--device")?,
            grant,
            project: field("--project")?,
            closure: field("--closure")?,
            commit,
            git_ref: field("--ref")?,
        })
    }
}

/// What this device's own clauses say of the grant, when its flow log holds the Commitment. The
/// audit is the one `carry show` inspects a proposal with, which writes nothing.
fn read_clauses(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    grant: &Cid,
    me: Option<&str>,
) -> FlowResult<ClauseReading> {
    let held = records
        .iter()
        .any(|(cid, record)| cid == grant && matches!(record, FlowRecord::Commitment(_)));
    let Some(me) = me.filter(|_| held) else {
        return Ok(ClauseReading::NotHeld);
    };
    let revocation = inspect_grant(root, records, grant, me)?
        .checks
        .into_iter()
        .find(|check| check.check == REVOCATION_AUDIT);
    Ok(match revocation {
        Some(check) if check.passed => ClauseReading::Standing,
        Some(check) if check.basis == GrantCheckBasis::Content => ClauseReading::Revoked,
        Some(check) => ClauseReading::Unreadable(check.detail),
        None => ClauseReading::Unreadable("the grant audit names no revocation check".into()),
    })
}

/// The served fold, or an error where the head table cannot be read. A missing table loads as an
/// empty one, so `None` is a table that could not be read. The fold then falls back to the caller's
/// checkout, whose log and roster may be older than the served store's.
pub(super) fn read_fold(root: &Path) -> FlowResult<DeviceFold> {
    let fold = DeviceFold::read(root);
    if fold.heads.is_none() {
        return Err(FlowError::Unavailable(
            "the peer head table cannot be read, so the log and roster to judge from are unknown"
                .into(),
        ));
    }
    Ok(fold)
}

/// When the signer's head was last folded, if the view of it was complete on both sides of the log
/// read, over one store, and names one channel root; `None` otherwise. A head whose root moved
/// between the two may have been folded in part when the log was read, a green before the red beside
/// it. A head announced again on an unchanged root names the same events, so it is no reason to
/// refuse.
pub(super) fn unmoved(before: &DeviceFold, after: &DeviceFold, signer: &str) -> Option<u64> {
    let (first, last) = (before.station_head(signer)?, after.station_head(signer)?);
    (before.root == after.root && first.root == last.root).then_some(last.folded_at)
}

/// The head table, read a last time, and then the clock. In this order and once: every record is
/// older than the time of the answer, and a device cannot be silent for one part of the answer and
/// heard for another.
pub(super) fn last_look(
    read: impl FnOnce() -> FlowResult<DeviceFold>,
    clock: impl FnOnce() -> DateTime<Utc>,
) -> FlowResult<(DeviceFold, DateTime<Utc>)> {
    let fold = read()?;
    Ok((fold, clock()))
}

/// Whether a head was heard, folded, confirmed, refused or announced, or the served store, the roster
/// or the silence limit changed, between the two reads. An announcement of an unchanged root counts
/// too: asking again costs less than telling it apart.
pub(super) fn heads_moved(first: &DeviceFold, last: &DeviceFold) -> bool {
    let read = |fold: &DeviceFold| {
        let heads = fold.heads.clone().map(|heads| {
            (
                heads.store,
                heads.devices,
                heads.channel.advertised,
                heads.channel.unsettled,
                heads.nacks,
                heads.own_log,
            )
        });
        (
            heads,
            fold.admission.clone(),
            fold.me.clone(),
            fold.freshness_s,
        )
    };
    read(first) != read(last)
}

/// `epr flow carry admit-update`. The clock is read last, after every record it is held against.
pub(in crate::flow) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (global, rest) = parse_global(args)?;
    let options = Options::parse(&rest)?;
    let before = read_fold(&global.root)?;
    let mut log = halt::read_log(&before.root)?;
    // Read again: the daemon folds while this runs, and the roster may have changed too.
    let fold = read_fold(&global.root)?;
    let signer_folded_at = unmoved(&before, &fold, options.signer);
    // The stop is asked of the second table and of the log read after it, so one that arrived
    // meanwhile counts. If that table names another store, `unmoved` has refused the signer.
    halt::read_on(&before.root, &mut log)?;
    let records = local_records(
        log.records
            .iter()
            .map(|(_, cid, record)| (*cid, record.clone()))
            .collect(),
    );
    let clauses = read_clauses(&before.root, &records, &options.grant, fold.me.as_deref())?;
    let (last, now) = last_look(|| read_fold(&global.root), Utc::now)?;
    let (halts, mut halt_view) = halt::reading(&fold, &log, &halt::indexed(&log), now);
    // A head heard since that table was read may carry a stop that neither read holds.
    if heads_moved(&fold, &last) {
        halt_view.moved();
    }
    let decision = admit_update(
        &records,
        &UpdateRequest {
            signer: options.signer,
            grant: &options.grant,
            project: options.project,
            closure: options.closure,
            commit: options.commit,
            git_ref: options.git_ref,
            me: fold.me.as_deref(),
            admits: &|device: &str| fold.admits(device),
            signer_folded_at,
            halts: &halts,
            halt_view: &halt_view,
            clauses,
            now,
        },
    );
    if global.json {
        println!("{}", serde_json::to_string_pretty(&decision)?);
    } else {
        decision.render();
    }
    Ok(if decision.admit {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use chrono::TimeDelta;
    use elohim_epr_rea::{atom_cid, AgentRef, Magnitude, ReaVerb};
    use eprfs_peer::DeviceHead;
    use serde_json::json;

    use super::*;

    const SIGNER: &str = "did:key:signer";
    const RECEIVER: &str = "did:key:receiver";
    const SIBLING: &str = "did:key:sibling";
    const STRANGER: &str = "did:key:stranger";
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn grant() -> Cid {
        atom_cid(&"the grant".to_string()).unwrap()
    }

    fn at(hour: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(&format!("2026-01-02T{hour}:00:00Z"))
            .unwrap()
            .with_timezone(&Utc)
    }

    fn event(tag: &str, slots: &[&str], via: &str) -> FlowEvent {
        let mut classified_as = vec![tag.to_string(), "subject".to_string()];
        classified_as.extend(slots.iter().map(ToString::to_string));
        classified_as.push(format!("via:{via}"));
        FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("human:fixture".into()),
            receiver: AgentRef("repo:fixture".into()),
            resource: grant(),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "dev-landing".into(),
            },
            process: None,
            in_scope_of: grant(),
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            occurred_at: "2026-01-02T00:00:00Z".into(),
            classified_as,
        }
    }

    /// The signer's grant, valid for the times given as text.
    fn cite(from: &str, until: &str) -> FlowEvent {
        event(
            "dev-landing:grant",
            &[
                "reason:grant",
                &format!("env:grant={}", grant()),
                &format!("env:runner={SIGNER}"),
                "env:project=eprfs",
                "env:ref=self/*",
                &format!("env:valid_from={from}"),
                &format!("env:valid_until={until}"),
                &format!("env:words={}", grant()),
            ],
            SIGNER,
        )
    }

    fn revoked(when: &str) -> FlowEvent {
        revoked_by(when, SIGNER)
    }

    fn revoked_by(when: &str, via: &str) -> FlowEvent {
        event(
            "dev-landing:grant",
            &["reason:grant", &format!("env:revoked_at={when}")],
            via,
        )
    }

    /// `event` as this device records it itself: with no folding device.
    fn recorded_here(mut event: FlowEvent) -> FlowEvent {
        event.classified_as.retain(|slot| !slot.starts_with("via:"));
        event
    }

    fn verdict(success: &str, via: &str) -> FlowEvent {
        event(
            "run:observation",
            &[
                "reason:verdict",
                "measure:gate-verdict@1",
                "env:project=eprfs",
                "env:closure=closure-a",
                &format!("env:commit={COMMIT}"),
                &format!("env:success={success}"),
            ],
            via,
        )
    }

    /// The answer at `now` over `events` beside the signer's green, with a complete view of the
    /// signer and no Commitment held. The signer and one sibling are admitted.
    fn answer(events: Vec<FlowEvent>, now: DateTime<Utc>) -> UpdateDecision {
        answer_with(events, now, Some(0), ClauseReading::NotHeld)
    }

    fn answer_with(
        mut events: Vec<FlowEvent>,
        now: DateTime<Utc>,
        signer_folded_at: Option<u64>,
        clauses: ClauseReading,
    ) -> UpdateDecision {
        events.push(verdict("true", SIGNER));
        let records: Vec<(Cid, FlowRecord)> = events
            .into_iter()
            .map(|event| {
                let record = FlowRecord::Event(event);
                (record.cid().unwrap(), record)
            })
            .collect();
        admit_update(
            &records,
            &UpdateRequest {
                signer: SIGNER,
                grant: &grant(),
                project: "eprfs",
                closure: "closure-a",
                commit: COMMIT,
                git_ref: "refs/heads/self/fixture",
                me: Some(RECEIVER),
                admits: &|device: &str| device == SIGNER || device == SIBLING,
                signer_folded_at,
                halts: &[],
                halt_view: &halt::View::default(),
                clauses,
                now,
            },
        )
    }

    const FROM: &str = "2026-01-02T10:00:00Z";
    const UNTIL: &str = "2026-01-02T12:00:00Z";

    #[test]
    fn the_window_opens_at_valid_from_and_is_closed_at_valid_until_and_at_revoked_at() {
        let tick = TimeDelta::nanoseconds(1);
        let outside = UpdateReason::GrantOutsideWindow;
        for (now, reason) in [
            (at("10") - tick, outside),
            (at("10"), UpdateReason::Admitted),
            (at("12") - tick, UpdateReason::Admitted),
            (at("12"), outside),
        ] {
            let answer = answer(vec![cite(FROM, UNTIL)], now);
            assert_eq!(answer.reason, reason, "{answer:?}");
            assert_eq!(answer.admit, reason == UpdateReason::Admitted, "{answer:?}");
        }
        for (now, reason) in [
            (at("11") - tick, UpdateReason::Admitted),
            (at("11"), UpdateReason::GrantRevoked),
        ] {
            let events = vec![cite(FROM, UNTIL), revoked("2026-01-02T11:00:00Z")];
            let answer = answer(events, now);
            assert_eq!(answer.reason, reason, "{answer:?}");
        }
    }

    #[test]
    fn a_grant_with_unreadable_or_overlong_times_is_not_verified() {
        for events in [
            vec![cite("yesterday", UNTIL)],
            vec![cite(FROM, "2026-01-02 noon")],
            vec![cite(FROM, "2026-01-03T10:00:01Z")],
            vec![cite(FROM, UNTIL), revoked("soon")],
        ] {
            let answer = answer(events, at("11"));
            assert_eq!(answer.reason, UpdateReason::GrantNotVerified, "{answer:?}");
            assert!(!answer.admit);
        }
        // Exactly 24 hours is still lawful.
        let day = answer(vec![cite(FROM, "2026-01-03T10:00:00Z")], at("11"));
        assert_eq!(day.reason, UpdateReason::Admitted, "{day:?}");
    }

    /// The receiver's own red counts even where the admission it was handed does not list it.
    #[test]
    fn a_red_folded_under_the_receivers_own_did_is_a_veto() {
        let red_from = |device: &str| {
            let events = vec![cite(FROM, UNTIL), verdict("false", device)];
            answer(events, at("11")).reason
        };
        assert_eq!(red_from(RECEIVER), UpdateReason::CandidateRed);
        assert_eq!(red_from(STRANGER), UpdateReason::Admitted);
    }

    /// A verdict of the measure project on the asked commit, at a closure of its own.
    fn measured(success: &str, via: &str) -> FlowEvent {
        let mut event = verdict(success, via);
        for slot in &mut event.classified_as {
            if slot == "env:project=eprfs" {
                *slot = "env:project=measure-build-forecast".into();
            } else if slot == "env:closure=closure-a" {
                *slot = "env:closure=closure-m".into();
            }
        }
        event
    }

    fn reason_beside(event: FlowEvent) -> UpdateReason {
        answer(vec![cite(FROM, UNTIL), event], at("11")).reason
    }

    #[test]
    fn a_red_measurement_is_no_veto_and_a_red_gate_still_is() {
        for via in [SIGNER, SIBLING, RECEIVER] {
            assert_eq!(
                reason_beside(measured("false", via)),
                UpdateReason::Admitted
            );
            let gate = verdict("false", via);
            assert_eq!(reason_beside(gate.clone()), UpdateReason::CandidateRed);
            // The measurement hides no gate red beside it.
            let events = vec![cite(FROM, UNTIL), measured("false", via), gate];
            assert_eq!(answer(events, at("11")).reason, UpdateReason::CandidateRed);
        }
        let here = recorded_here(measured("false", SIGNER));
        assert_eq!(reason_beside(here), UpdateReason::Admitted);
    }

    /// Only the exact project name, said once, away from the asked closure and with no build note
    /// that says otherwise, reads as a measurement.
    #[test]
    fn a_gate_red_labelled_as_a_measure_still_refuses() {
        let with = |mut event: FlowEvent, slot: &str| {
            event.classified_as.insert(2, slot.into());
            event
        };
        let named = |project: &str| {
            let mut event = measured("false", SIGNER);
            for slot in &mut event.classified_as {
                if slot.starts_with("env:project=") {
                    *slot = format!("env:project={project}");
                }
            }
            event
        };
        let gate = verdict("false", SIGNER);
        let mut asked_closure = measured("false", SIGNER);
        for slot in &mut asked_closure.classified_as {
            if slot.starts_with("env:closure=") {
                *slot = "env:closure=closure-a".into();
            }
        }
        for (name, event) in [
            ("a class slot", with(gate.clone(), "env:runClass=measure")),
            (
                "both names",
                with(gate, "env:project=measure-build-forecast"),
            ),
            ("a like name", named("measure-eprfs")),
            ("a longer name", named("measure-build-forecast ")),
            ("no name", named("")),
            ("the asked closure", asked_closure),
            (
                "both closures",
                with(measured("false", SIGNER), "env:closure=closure-a"),
            ),
            (
                "a build note that does not vouch for it",
                with(measured("false", SIGNER), "env:buildNote=AAAA"),
            ),
        ] {
            assert_eq!(reason_beside(event), UpdateReason::CandidateRed, "{name}");
        }
    }

    /// Asked about the measure project itself, its green tests no candidate.
    #[test]
    fn a_green_measurement_admits_nothing() {
        let mut grant_cite = cite(FROM, UNTIL);
        for slot in &mut grant_cite.classified_as {
            if slot == "env:project=eprfs" {
                *slot = "env:project=measure-build-forecast".into();
            }
        }
        let records: Vec<(Cid, FlowRecord)> = [grant_cite, measured("true", SIGNER)]
            .into_iter()
            .map(|event| {
                let record = FlowRecord::Event(event);
                (record.cid().unwrap(), record)
            })
            .collect();
        let answer = admit_update(
            &records,
            &UpdateRequest {
                signer: SIGNER,
                grant: &grant(),
                project: "measure-build-forecast",
                closure: "closure-m",
                commit: COMMIT,
                git_ref: "refs/heads/self/fixture",
                me: Some(RECEIVER),
                admits: &|device: &str| device == SIGNER,
                signer_folded_at: Some(0),
                halts: &[],
                halt_view: &halt::View::default(),
                clauses: ClauseReading::NotHeld,
                now: at("11"),
            },
        );
        assert_eq!(answer.reason, UpdateReason::CandidateUntested, "{answer:?}");
        assert!(!answer.admit);
    }

    /// A revocation counts from every device this one hears, not from the signer alone, and a time
    /// that does not parse is no reason to read past it.
    #[test]
    fn a_revocation_counts_wherever_an_admitted_device_recorded_it() {
        let reason_beside =
            |revocation: FlowEvent| answer(vec![cite(FROM, UNTIL), revocation], at("11")).reason;
        for (when, reason) in [
            ("2026-01-02T10:30:00Z", UpdateReason::GrantRevoked),
            ("soon", UpdateReason::GrantNotVerified),
            ("2026-01-02T11:30:00Z", UpdateReason::Admitted),
        ] {
            let here = recorded_here(revoked(when));
            assert_eq!(reason_beside(here), reason, "{when} recorded here");
            for via in [SIGNER, SIBLING, RECEIVER] {
                let folded = revoked_by(when, via);
                assert_eq!(reason_beside(folded), reason, "{when} from {via}");
            }
            // A device the roster does not admit ends nothing.
            assert_eq!(
                reason_beside(revoked_by(when, STRANGER)),
                UpdateReason::Admitted,
                "{when}"
            );
        }
    }

    /// The clock of the device that ended it is ahead, and nothing of this device's own follows.
    #[test]
    fn an_end_stated_ahead_of_now_refuses_every_update() {
        for via in [SIGNER, SIBLING] {
            let ahead = at("11").timestamp() + 600;
            let end = event(
                "dev-landing:grant-end",
                &[
                    "reason:grant-end",
                    "measure:dev-landing@1",
                    &format!("env:at={ahead}"),
                ],
                via,
            );
            let answer = answer(vec![cite(FROM, UNTIL), end], at("11"));
            assert_eq!(answer.reason, UpdateReason::GrantRevoked, "{answer:?}");
        }
    }

    #[test]
    fn a_held_commitments_clauses_refuse_when_they_revoke_it_or_cannot_be_read() {
        for (clauses, reason) in [
            (ClauseReading::NotHeld, UpdateReason::Admitted),
            (ClauseReading::Standing, UpdateReason::Admitted),
            (ClauseReading::Revoked, UpdateReason::GrantRevoked),
            (
                ClauseReading::Unreadable("no brit".into()),
                UpdateReason::GrantNotVerified,
            ),
        ] {
            let answer = answer_with(vec![cite(FROM, UNTIL)], at("11"), Some(0), clauses);
            assert_eq!(answer.reason, reason, "{answer:?}");
        }
    }

    #[test]
    fn the_view_of_the_signer_must_be_complete_and_no_later_than_now() {
        let now = u64::try_from(at("11").timestamp_millis()).unwrap();
        for (folded_at, reason) in [
            (Some(now), UpdateReason::Admitted),
            (Some(now + 1), UpdateReason::ClockBehindFold),
            (None, UpdateReason::SignerViewIncomplete),
        ] {
            let grant = vec![cite(FROM, UNTIL)];
            let answer = answer_with(grant, at("11"), folded_at, ClauseReading::NotHeld);
            assert_eq!(answer.reason, reason, "{answer:?}");
        }
    }

    /// A head folded between the clock and the table would be later than the answer.
    #[test]
    fn the_clock_is_read_after_the_last_look_at_the_table() {
        let looked = std::cell::Cell::new(false);
        let read = || {
            looked.set(true);
            Ok(DeviceFold {
                root: "/served".into(),
                me: None,
                admission: None,
                heads: None,
                freshness_s: None,
                max_skew_s: None,
            })
        };
        let clock = || {
            assert!(looked.get(), "the clock was read first");
            at("11")
        };
        assert_eq!(last_look(read, clock).unwrap().1, at("11"));
    }

    /// The daemon may fold part of the signer's next head while the log is read.
    #[test]
    fn a_view_that_moved_while_the_log_was_read_is_not_complete() {
        let head = |seq: u64, root: &[u8], folded_at: u64| DeviceHead {
            seq,
            root: eprfs_core::BlobCid::compute(root),
            at: 1,
            highest_at: None,
            folded: BTreeMap::new(),
            folded_at,
            events_folded: 1,
            nack: eprfs_peer::NackLeaf::default(),
            coverage: None,
        };
        // A fold of the store at `root`, with `head` the last one heard from the signer.
        let fold = |root: &str, head: Option<&DeviceHead>| {
            let mut heads = eprfs_peer::HeadTable::default();
            if let Some(head) = head {
                heads.channel.advertised.insert(SIGNER.into(), head.seq);
                heads.devices.insert(SIGNER.into(), head.clone());
            }
            DeviceFold {
                root: root.into(),
                me: None,
                admission: None,
                heads: Some(heads),
                freshness_s: None,
                max_skew_s: None,
            }
        };
        let unmoved = |before, after| {
            super::unmoved(&fold("/served", before), &fold("/served", after), SIGNER)
        };
        let first = head(7, b"one root", 100);
        assert_eq!(unmoved(Some(&first), Some(&first)), Some(100));
        // The daemon serves another store by the second read: its log was not the one read.
        let (here, there) = (fold("/served", Some(&first)), fold("/other", Some(&first)));
        assert_eq!(super::unmoved(&here, &there, SIGNER), None);
        // A head heard and not folded yet is what a stop arrives in.
        let mut heard = fold("/served", Some(&first));
        assert!(!heads_moved(&here, &heard));
        let table = heard.heads.as_mut().unwrap();
        table.channel.advertised.insert(SIGNER.into(), 8);
        assert!(heads_moved(&here, &heard));
        // A device marked meanwhile may lack a stop here, whatever its number.
        let mut marked = fold("/served", Some(&first));
        let table = marked.heads.as_mut().unwrap();
        table.channel.unsettled = Some(BTreeSet::from([SIGNER.to_string()]));
        assert!(heads_moved(&here, &marked));
        let mut other = fold("/served", Some(&first));
        other.me = Some("did:key:another".into());
        assert!(heads_moved(&here, &other));
        let mut other = fold("/served", Some(&first));
        other.freshness_s = Some(1);
        assert!(heads_moved(&here, &other));
        // Announced again on the same root: the same events, folded later.
        let again = head(8, b"one root", 200);
        assert_eq!(unmoved(Some(&first), Some(&again)), Some(200));
        // A new root, or a view incomplete on either side of the read.
        let next = head(8, b"another root", 200);
        assert_eq!(unmoved(Some(&first), Some(&next)), None);
        assert_eq!(unmoved(Some(&first), None), None);
        assert_eq!(unmoved(None, Some(&next)), None);
    }

    #[test]
    fn a_ref_is_one_plainly_spelled_branch() {
        for name in ["self/x", "self/x-1_2.3+4", "Dev-notes"] {
            let git_ref = format!("refs/heads/{name}");
            assert_eq!(branch_name(&git_ref), Some(name));
        }
        for name in [
            "self/x/",
            "self//x",
            "/self/x",
            "-self/x",
            "self/-x",
            ".self/x",
            "self/x.",
            "self/x.lock",
            "self.lock/x",
            "self/x..y",
            "self/x y",
            "self/x\ny",
            "self/x@{1}",
            "self/\u{430}",
        ] {
            let git_ref = format!("refs/heads/{name}");
            assert_eq!(branch_name(&git_ref), None, "{name:?}");
        }
    }

    #[test]
    fn a_verified_derivation_admits_only_a_full_keyed_pass_for_the_commit() {
        let verified = |result: serde_json::Value| VerifiedDerivation {
            produce: "produce".into(),
            corpus_verified: None,
            output: "output".into(),
            method: "method".into(),
            input: "input".into(),
            input_form: "projected".into(),
            note: "note".into(),
            signer: "signer".into(),
            signer_binding: "channel-claim".into(),
            basis: "computed".into(),
            deterministic: true,
            result,
        };
        let pass =
            json!({"v": 1, "verdict": "pass", "full": true, "bytes": "key", "commit": COMMIT});
        assert_eq!(
            computed_basis(COMMIT, &verified(pass.clone())),
            Ok(Basis::Computed)
        );
        let refused = |derivation: &VerifiedDerivation| {
            let (reason, checks) = computed_basis(COMMIT, derivation).unwrap_err();
            assert_eq!(reason, UpdateReason::CandidateVerdictRefused);
            assert_eq!(checks.len(), 1, "{checks:?}");
        };
        for (field, value) in [
            ("verdict", json!("fail")),
            ("full", json!(false)),
            ("bytes", json!("other")),
            ("commit", json!("89abcdef0123456789abcdef0123456789abcdef")),
        ] {
            let mut changed = pass.clone();
            changed[field] = value;
            refused(&verified(changed));
            let mut missing = pass.clone();
            missing.as_object_mut().unwrap().remove(field);
            refused(&verified(missing));
        }
        refused(&VerifiedDerivation {
            deterministic: false,
            ..verified(pass.clone())
        });
        refused(&VerifiedDerivation {
            input_form: "raw".into(),
            ..verified(pass)
        });
    }
}
