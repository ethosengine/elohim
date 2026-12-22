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
//! 1. this workspace stands on its roster, and the roster admits the signer;
//! 2. the ref is a branch other than `dev` and `main`;
//! 3. no void names the grant, and the signer's own folded grant `Cite` covers the project and the
//!    ref now;
//! 4. no verdict from this device or an admitted one says the commit is red for the project, under
//!    any closure;
//! 5. the signer itself recorded a green for exactly this project, closure and commit, and any
//!    derivation that green carries holds and signs a full keyed pass for the same commit.
//!
//! An ambiguous record never admits: a verdict that names the project and commit without stating
//! its success exactly once counts as red, and a green naming more than one folding device counts
//! as nobody's.
//!
//! What an admission does not say:
//!
//! - The grant `Cite` and an untyped green (`basis: channel`) are the signer's own statements,
//!   authenticated only by the channel they were folded from.
//! - A revocation counts only when the signer's own fold carries it. One recorded here or folded
//!   from another device does not refuse; a void does, whichever device recorded it.
//! - Carrier records are not read, so a green the signer's own carrier record disputes (a non-zero
//!   exit, a stopped run, the candidate's own machinery) still admits; `admit-verdict` reads them.
//! - The answer covers the records this device holds. A record it refused or quarantined, or has
//!   not folded yet, may be a void, a revocation or a red, and nothing here reports that gap.

use std::collections::BTreeMap;
use std::process::ExitCode;

use chrono::{DateTime, Utc};
use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord};
use serde::Serialize;

use super::admit::{
    covers_project, env_values, folded_reading, stamp, Class, Failures, GATE_VERDICT_MEASURE,
    HEADS_PREFIX, REVOKED_CHECK, SHARED_BRANCHES, WINDOW_CHECK,
};
use super::grant::{grant_is_voided, one_slot, read_records};
use super::DeviceFold;
use crate::artifact::gate_use::drawable;
use crate::covenant::glob_matches;
use crate::flow::note::{MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::{flag_hint, intend, parse_global, FlowError, FlowResult, ADMIT_UPDATE_USAGE};
use crate::peer::verdict_derivation::{judge, DerivationClaim, VerifiedDerivation};

/// The closed set of answers. One admits; every other one refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum UpdateReason {
    /// Every check held.
    Admitted,
    /// This workspace stands on no roster, so it can admit no device.
    NotADevice,
    /// The roster does not admit the signer now.
    SignerNotAdmitted,
    /// The ref is no branch, or the ref or the grant's refs reach `dev` or `main`.
    TargetRefused,
    /// The signer's fold carries no `Cite` stating the grant.
    GrantAbsent,
    /// A void names the grant.
    GrantVoided,
    /// The grant's statement fails a check, or does not cover the project.
    GrantNotVerified,
    /// The grant is revoked.
    GrantRevoked,
    /// Now is before the grant's `validFrom`, or at or after its `validUntil`.
    GrantOutsideWindow,
    /// The grant does not cover the ref.
    GrantRefOutside,
    /// A verdict for this project and commit is red, or does not state its success once.
    CandidateRed,
    /// The signer recorded no green for exactly this project, closure and commit.
    CandidateUntested,
    /// The signer's green carries a derivation that does not hold, or whose signed result is not a
    /// full keyed pass for the commit.
    CandidateVerdictRefused,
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

/// One question, and the admission it is answered with.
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
    }
}

/// Why the first failing check refused, and the checks that failed there.
type Refusal = (UpdateReason, Vec<String>);

fn refusal(reason: UpdateReason, check: &str) -> Refusal {
    (reason, vec![check.to_string()])
}

/// Answer one update question from `records`, this device's flow log. Pure over its inputs.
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
    }
}

fn decide(records: &[(Cid, FlowRecord)], request: &UpdateRequest<'_>) -> Result<Basis, Refusal> {
    let Some(me) = request.me else {
        return Err(refusal(
            UpdateReason::NotADevice,
            "this workspace stands on its roster",
        ));
    };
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
    if SHARED_BRANCHES.contains(&branch) {
        return Err(refusal(
            UpdateReason::TargetRefused,
            "the ref is not dev or main",
        ));
    }
    grant_covers(records, request, branch)?;
    candidate_is_green(records, request, me)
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
    if grant_is_voided(records, request.grant) {
        return Err(refusal(
            UpdateReason::GrantVoided,
            "no void names the grant",
        ));
    }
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
        (Class::Revoked, UpdateReason::GrantRevoked),
        (Class::Window, UpdateReason::GrantOutsideWindow),
    ]
    .into_iter()
    .find_map(|(class, reason)| failures.has(class).then_some(reason))
    .or_else(|| (!ref_covered).then_some(UpdateReason::GrantRefOutside))
}

/// The shared reading words its two time checks for a carrier's exit; here the time is now.
fn as_of_now(check: String) -> String {
    match check.as_str() {
        WINDOW_CHECK => "the time of this update is inside the grant's window".into(),
        REVOKED_CHECK => "the grant is not revoked at the time of this update".into(),
        _ => check,
    }
}

/// No red stands against the commit, and the signer's own green for it holds.
fn candidate_is_green(
    records: &[(Cid, FlowRecord)],
    request: &UpdateRequest<'_>,
    me: &str,
) -> Result<Basis, Refusal> {
    let verdicts: Vec<&FlowEvent> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event) => Some(event),
            _ => None,
        })
        .filter(|event| names_candidate(event, request))
        .collect();
    let heard = |event: &FlowEvent| {
        let devices = folding_devices(event);
        devices.is_empty()
            || devices
                .iter()
                .any(|&device| device == me || (request.admits)(device))
    };
    if verdicts
        .iter()
        .any(|&event| heard(event) && env_values(event, "success").as_slice() != ["true"])
    {
        return Err(refusal(
            UpdateReason::CandidateRed,
            "every verdict heard for the project and commit states success once",
        ));
    }
    let mut basis = None;
    for event in verdicts
        .into_iter()
        .filter(|event| is_signers_green(event, request))
    {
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

/// A gate verdict that names the project and the commit in any slot, however many it carries.
fn names_candidate(event: &FlowEvent, request: &UpdateRequest<'_>) -> bool {
    event
        .classified_as
        .iter()
        .any(|slot| slot.strip_prefix(MEASURE_SLOT_PREFIX) == Some(GATE_VERDICT_MEASURE))
        && env_values(event, "project").contains(&request.project)
        && env_values(event, "commit").contains(&request.commit)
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
fn folding_devices(event: &FlowEvent) -> Vec<&str> {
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

/// `epr flow carry admit-update`. The clock is read last, after every record it is held against.
pub(in crate::flow) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (global, rest) = parse_global(args)?;
    let options = Options::parse(&rest)?;
    let fold = DeviceFold::read(&global.root);
    // A missing table loads as an empty one, so `None` is a table that could not be read. The fold
    // then falls back to the caller's checkout, whose log and roster may be older than the served
    // store's.
    if fold.heads.is_none() {
        return Err(FlowError::Unavailable(
            "the peer head table cannot be read, so the log and roster to judge from are unknown"
                .into(),
        ));
    }
    let records = read_records(&fold.root)?;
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
            now: Utc::now(),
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
    use chrono::TimeDelta;
    use elohim_epr_rea::{atom_cid, AgentRef, Magnitude, ReaVerb};
    use serde_json::json;

    use super::*;

    const SIGNER: &str = "did:key:signer";
    const RECEIVER: &str = "did:key:receiver";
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
        event(
            "dev-landing:grant",
            &["reason:grant", &format!("env:revoked_at={when}")],
            SIGNER,
        )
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

    /// The answer at `now` over `events` beside the signer's green. Only the signer is admitted.
    fn answer(mut events: Vec<FlowEvent>, now: DateTime<Utc>) -> UpdateDecision {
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
                admits: &|device: &str| device == SIGNER,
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
        assert_eq!(red_from("did:key:stranger"), UpdateReason::Admitted);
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
