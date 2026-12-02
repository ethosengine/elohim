//! Native carry-grant Commitments, crossings, and verification.
//!
//! Issuance appends one existing REA `Commitment`; verification derives a structured answer from
//! the flow store, Brit's signed covenant note, and the durable session envelope.
//! Verification is read-only by default. Only the explicit `--void-on-failure` path consumes a
//! failed result to append the observation, feedback, and crossing void.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use chrono::{DateTime, SecondsFormat, Utc};
use cid::Cid;
use elohim_epr_rea::{
    decode_flow_records, AgentRef, Commitment, CommitmentState, FlowRecord, FlowStore, ReaVerb,
    ResourceSpec, SidecarFlowStore,
};
use serde::Serialize;

use crate::covenant::{
    grant_clause_status, grant_clause_status_as_of, grant_is_revoked, grant_is_revoked_as_of,
    GrantClause, GrantClauseStatus,
};
use crate::{actor, device_key, session_envelope};

use crate::flow::intend::EventCommon;
use crate::flow::note::{self, REASON_SLOT_PREFIX};
use crate::flow::{
    head_commit_provenance, intend, measures, repository_agent, repository_scope, FlowError,
    FlowResult,
};

mod audit;
use audit::{audit, AuditInput};

const GRANT_CLASS: &str = "carry-grant@1";
pub(crate) const RUNNER_PREFIX: &str = "runner:";
pub(crate) const PROJECT_PREFIX: &str = "project:";
pub(crate) const REF_PREFIX: &str = "ref:";
const WORDS_PREFIX: &str = "words:";
pub(crate) const GRANT_KIND: &str = "grant";
const VOID_ENV_PREFIX: &str = "env:void=";
const UNVERIFIED_MEASURE: &str = "carry-grant-unverified@1";

/// Failures internal to the grant's own records are the only failures that may void it. Every
/// audit row derives its public `voids` field from this list, and the effect path consumes that
/// field, so verifier-local absence can never become a second eligibility rule.
const VOIDING_CHECKS: [&str; 8] = [
    "provider matches clause party",
    "clause runner matches commitment runner",
    "projects match as sets",
    "refs match as sets",
    "validUntil matches",
    "validity is at most 24 hours after validFrom",
    "clause payload has Brit grantsCarry shape",
    "clause refs exclude dev and main",
];

fn check_voids(name: &str) -> bool {
    VOIDING_CHECKS.contains(&name)
}

/// Append the one native Commitment named by a verified grantsCarry clause.
pub(crate) fn write_commitment_once(root: &Path, clause: &GrantClause) -> FlowResult<String> {
    intend::served_store_guard(root)?;
    let receiver = repository_agent(root)?;
    let scope = repository_scope(root)?;
    let mut classified_as = vec![
        GRANT_CLASS.to_string(),
        format!("{RUNNER_PREFIX}{}", clause.runner),
    ];
    classified_as.extend(
        clause
            .projects
            .iter()
            .map(|project| format!("{PROJECT_PREFIX}{project}")),
    );
    classified_as.extend(
        clause
            .refs
            .iter()
            .map(|branch| format!("{REF_PREFIX}{branch}")),
    );
    classified_as.push(format!("{WORDS_PREFIX}{}", clause.cid));
    let commitment = FlowRecord::Commitment(Commitment {
        action: ReaVerb::Use,
        provider: AgentRef(clause.party.clone()),
        receiver,
        resource_spec: ResourceSpec {
            quantity: None,
            classified_as,
        },
        in_scope_of: scope,
        valid_from: Some(clause.valid_from.to_rfc3339()),
        valid_until: Some(clause.valid_until.to_rfc3339()),
        state: CommitmentState::Active,
        satisfies: Vec::new(),
        bound: None,
    });
    let commitment_cid = commitment.cid()?;
    let mut store = SidecarFlowStore::open(root)?.transaction()?;
    let records = store.records()?;
    if let Some((existing, _)) = commitments_for_clause_in(&records, &clause.cid).first() {
        return Err(FlowError::InvalidArguments(format!(
            "grantsCarry clause {} already has Commitment {existing}",
            clause.cid
        )));
    }
    let event = grant_crossing(root, clause, commitment_cid)?;
    store.append_batch(vec![commitment, event])?;
    Ok(commitment_cid.to_string())
}

fn grant_crossing(
    root: &Path,
    clause: &GrantClause,
    commitment_cid: Cid,
) -> FlowResult<FlowRecord> {
    let receiver = repository_agent(root)?;
    let scope = repository_scope(root)?;
    let attribution = note::resolve_attribution(root, None, Some(&clause.session), &clause.party);
    let provider = attribution.provider(&clause.party);
    let occurred_at = clause.valid_from.to_rfc3339();
    let mut env = vec![
        ("grant".to_string(), commitment_cid.to_string()),
        ("runner".to_string(), clause.runner.clone()),
    ];
    env.extend(
        clause
            .projects
            .iter()
            .map(|project| ("project".to_string(), project.clone())),
    );
    env.extend(
        clause
            .refs
            .iter()
            .map(|branch| ("ref".to_string(), branch.clone())),
    );
    env.extend([
        ("valid_from".to_string(), clause.valid_from.to_rfc3339()),
        ("valid_until".to_string(), clause.valid_until.to_rfc3339()),
        ("words".to_string(), clause.cid.clone()),
        ("clause_session".to_string(), clause.session.clone()),
        ("clause_at".to_string(), clause.valid_from.to_rfc3339()),
    ]);
    Ok(intend::event_record(
        GRANT_KIND,
        ReaVerb::Cite,
        commitment_cid,
        Vec::new(),
        env,
        &EventCommon {
            provider: &provider,
            receiver: &receiver,
            scope: &scope,
            occurred_at: &occurred_at,
            unit_slot: None,
            attribution: &attribution,
        },
    ))
}

/// Append at most one verifier-authored void of this grant Commitment.
pub(crate) fn write_void_once(
    root: &Path,
    commitment: &str,
    reason: &str,
    session: &str,
    runner: &str,
) -> FlowResult<bool> {
    intend::served_store_guard(root)?;
    let commitment: Cid = commitment.parse().map_err(|_| {
        FlowError::InvalidArguments(format!(
            "cannot void grant: `{commitment}` is not a Commitment CID"
        ))
    })?;
    let receiver = repository_agent(root)?;
    let scope = repository_scope(root)?;
    let (author, _) = head_commit_provenance(root).ok_or_else(|| {
        FlowError::InvalidArguments("cannot date grant void: repository has no HEAD commit".into())
    })?;
    let occurred_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let attribution = note::resolve_runner_attribution(root, runner, &author);
    // A machine's void names no commit author: its provider is the steward slot's human (the
    // device's standing), else the runner itself; never HEAD's git author, which would cross.
    let provider = attribution
        .steward
        .clone()
        .unwrap_or_else(|| runner.to_string());
    let mut store = SidecarFlowStore::open(root)?.transaction()?;
    let records = store.records()?;
    if grant_is_voided(&records, &commitment) {
        return Ok(false);
    }
    if !records
        .iter()
        .any(|(cid, record)| cid == &commitment && matches!(record, FlowRecord::Commitment(_)))
    {
        return Err(FlowError::InvalidArguments(format!(
            "cannot void grant Commitment {commitment}: it is absent from the local flow log"
        )));
    }
    let event = intend::event_record(
        GRANT_KIND,
        ReaVerb::Cite,
        commitment,
        Vec::new(),
        vec![
            ("void".to_string(), reason.to_string()),
            ("voided_by".to_string(), session.to_string()),
            ("runner".to_string(), runner.to_string()),
        ],
        &EventCommon {
            provider: &provider,
            receiver: &receiver,
            scope: &scope,
            occurred_at: &occurred_at,
            unit_slot: None,
            attribution: &attribution,
        },
    );
    store.append(event)?;
    Ok(true)
}

/// Whether any `grant` Cite carrying `env:void` names this Commitment, written here or folded.
pub(crate) fn grant_is_voided(records: &[(Cid, FlowRecord)], commitment: &Cid) -> bool {
    records.iter().any(|(_, record)| match record {
        FlowRecord::Event(event) => {
            event.action == ReaVerb::Cite
                && &event.resource == commitment
                && event
                    .classified_as
                    .iter()
                    .any(|slot| slot == &format!("{REASON_SLOT_PREFIX}{GRANT_KIND}"))
                && event
                    .classified_as
                    .iter()
                    .any(|slot| slot.starts_with(VOID_ENV_PREFIX))
        }
        _ => false,
    })
}

/// The Commitment, if any, whose resource classification names this clause.
pub(crate) fn commitment_for_clause(root: &Path, clause: &str) -> FlowResult<Option<String>> {
    Ok(commitments_for_clause_in(&read_records(root)?, clause)
        .first()
        .map(|(cid, _)| cid.clone()))
}

fn commitments_for_clause_in(
    records: &[(Cid, FlowRecord)],
    clause: &str,
) -> Vec<(String, Commitment)> {
    let slot = format!("{WORDS_PREFIX}{clause}");
    records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Commitment(commitment)
                if commitment.resource_spec.classified_as.contains(&slot) =>
            {
                Some((cid.to_string(), commitment.clone()))
            }
            _ => None,
        })
        .collect()
}

/// Which identifier form selected a verification.
#[derive(Clone, Copy)]
pub(crate) enum VerifyTarget<'a> {
    Commitment(&'a str),
    Clause(&'a str),
}

/// One named audit result. Order is the audit order and therefore the text result's first failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum GrantCheckBasis {
    Content,
    Unreadable,
}

/// One named audit result. `basis` says whether a failure determines the grant's content or only
/// establishes that this verifier could not read the evidence needed for the check.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GrantCheck {
    pub check: &'static str,
    pub passed: bool,
    pub basis: GrantCheckBasis,
    pub voids: bool,
    pub detail: String,
}

/// Complete audit result; the default verifier returns it without writing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GrantVerification {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commitment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clause: Option<String>,
    pub checks: Vec<GrantCheck>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub commitments: Vec<GrantCommitmentVerification>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) verified_bound: Option<VerifiedGrantBound>,
}

/// The carrying device's local view of the signed fields for a specific Commitment.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct VerifiedGrantBound {
    pub(super) steward: String,
    pub(super) runner: String,
    pub(super) projects: Vec<String>,
    pub(super) refs: Vec<String>,
    valid_from: String,
    valid_until: String,
}

impl VerifiedGrantBound {
    fn current(clause: GrantClause, commitment: &Commitment, now: DateTime<Utc>) -> Option<Self> {
        // The legacy audit checks that validUntil agrees and the signed interval is bounded.
        // A reader acting now also needs the same effective start on both records.
        let from = DateTime::parse_from_rfc3339(commitment.valid_from.as_deref()?).ok()?;
        if from != clause.valid_from || now < from {
            return None;
        }
        Some(Self {
            steward: clause.party,
            runner: clause.runner,
            projects: clause.projects,
            refs: clause.refs,
            valid_from: clause.valid_from.to_rfc3339(),
            valid_until: clause.valid_until.to_rfc3339(),
        })
    }
}

/// Every candidate considered for `verify-grant --clause`; a planted first record cannot hide a
/// later valid Commitment, and JSON callers retain the full audit trail.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GrantCommitmentVerification {
    pub commitment: String,
    pub status: &'static str,
    pub checks: Vec<GrantCheck>,
}

impl GrantVerification {
    pub(crate) fn verified(&self) -> bool {
        self.status == "verified"
    }

    pub(crate) fn render(&self) {
        match self.status {
            "verified" => println!("verified"),
            "orphan" => println!("orphan"),
            _ => println!(
                "failed: {}",
                self.checks
                    .iter()
                    .find(|check| !check.passed)
                    .map_or("unknown check", |check| check.check)
            ),
        }
    }

    pub(crate) fn exit_code(&self) -> ExitCode {
        if self.verified() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}

/// Verify one carry grant from local durable records without writing any record or observation.
pub(crate) fn verify_grant(root: &Path, target: VerifyTarget<'_>) -> FlowResult<GrantVerification> {
    let records = read_records(root)?;
    match target {
        VerifyTarget::Commitment(raw) => {
            let cid: Cid = raw.parse().map_err(|_| {
                FlowError::InvalidArguments(format!(
                    "verify-grant `{raw}` is not a content identifier"
                ))
            })?;
            verify_exact(root, &records, &cid, raw, GrantRead::CurrentCommitment)
        }
        VerifyTarget::Clause(clause) => {
            let _: Cid = clause.parse().map_err(|_| {
                FlowError::InvalidArguments(format!(
                    "verify-grant --clause `{clause}` is not a content identifier"
                ))
            })?;
            let candidates = commitments_for_clause_in(&records, clause);
            if candidates.is_empty() {
                if matches!(
                    grant_clause_status(root, clause),
                    GrantClauseStatus::Verified { .. }
                ) {
                    return Ok(GrantVerification {
                        status: "orphan",
                        commitment: None,
                        clause: Some(clause.to_string()),
                        checks: Vec::new(),
                        commitments: Vec::new(),
                        verified_bound: None,
                    });
                }
                return verify_missing_clause_commitment(root, clause);
            }
            let results = candidates
                .iter()
                .map(|(cid, commitment)| {
                    verify_one(
                        root,
                        &records,
                        cid,
                        Some(commitment),
                        GrantRead::ClauseCandidate,
                    )
                })
                .collect::<FlowResult<Vec<_>>>()?;
            Ok(select_clause_result(clause, results))
        }
    }
}

/// Checks whose failure is a grant's lawful end rather than a breach.
const LAWFUL_ENDS: [&str; 2] = [
    "grant has not expired",
    "no revokesClause names the grant clause",
];

/// Verify and, only when explicitly requested by the caller, record the failed audit's local
/// observation, steward feedback, and one crossing void before returning the post-void audit.
pub(crate) fn verify_grant_voiding_failure(
    root: &Path,
    target: VerifyTarget<'_>,
    session: &str,
) -> FlowResult<GrantVerification> {
    let runner = validate_voiding_session(root, session)?;
    let result = verify_grant(root, target)?;
    if result.verified() {
        return Ok(result);
    }
    let failing_check = result
        .checks
        .iter()
        .find(|check| !check.passed)
        .ok_or_else(|| {
            FlowError::InvalidArguments(
                "--void-on-failure found no failed check to classify".into(),
            )
        })?;
    if !failing_check.voids {
        if failing_check.basis == GrantCheckBasis::Unreadable {
            eprintln!(
                "did not void because the verifier could not read `{}`",
                failing_check.check
            );
        } else if LAWFUL_ENDS.contains(&failing_check.check) {
            eprintln!(
                "did not void: the grant ended (`{}`), which is not a breach",
                failing_check.check
            );
        } else {
            eprintln!(
                "did not void: `{}` is not a failure internal to the grant's own records",
                failing_check.check
            );
        }
        return Ok(result);
    }
    let commitment = result.commitment.as_deref().ok_or_else(|| {
        FlowError::InvalidArguments(
            "--void-on-failure needs an existing grant Commitment; an orphan clause has no Commitment to void"
                .into(),
        )
    })?;
    let clause_cid = result.clause.as_deref().ok_or_else(|| {
        FlowError::InvalidArguments(
            "--void-on-failure cannot identify the grantsCarry clause named by this Commitment"
                .into(),
        )
    })?;
    let clause_status = grant_clause_status(root, clause_cid);
    let clause = clause_identity(&clause_status).ok_or_else(|| {
        FlowError::InvalidArguments(format!(
            "--void-on-failure cannot address feedback: clause {clause_cid} is unavailable"
        ))
    })?;
    let failing_check = failing_check.check;
    let env = BTreeMap::from([
        ("check".to_string(), failing_check.to_string()),
        ("clause_session".to_string(), clause.session.clone()),
        ("runner".to_string(), runner.clone()),
    ]);
    if !write_void_once(root, commitment, failing_check, session, &runner)? {
        return verify_grant(root, target);
    }
    note::observe_as_runner(
        root,
        "observation",
        UNVERIFIED_MEASURE,
        commitment,
        1.0,
        None,
        &env,
        Some(&format!(
            "carry grant verification failed at `{failing_check}`; clause recorded by session {}",
            clause.session
        )),
        &runner,
        &measures::default_measures(root),
    )?;
    crate::feedback::capture_carry_grant_unverified(
        root,
        &clause.party,
        &clause.cid,
        commitment,
        failing_check,
        &clause.session,
        session,
    )
    .map_err(|error| FlowError::Unavailable(format!("grant feedback capture: {error}")))?;
    verify_grant(root, target)
}

fn validate_voiding_session(root: &Path, session: &str) -> FlowResult<String> {
    let runner = session_envelope::require_live_on_this_device(session).map_err(|reason| {
        FlowError::InvalidArguments(format!(
            "--void-on-failure requires --session to name a live envelope on this device: {reason}"
        ))
    })?;
    if !root.join(".eprfs/status/actors.jsonl").is_file() {
        return Err(FlowError::InvalidArguments(format!(
            "--void-on-failure requires session `{session}` to carry an actor claim; the actor sidecar is absent"
        )));
    }
    match actor::current_claim(root, session) {
        Ok(Some(_)) => Ok(runner),
        Ok(None) => Err(FlowError::InvalidArguments(format!(
            "--void-on-failure requires session `{session}` to carry an actor claim"
        ))),
        Err(error) => Err(FlowError::InvalidArguments(format!(
            "--void-on-failure could not read session `{session}`'s actor claim: {error}"
        ))),
    }
}

fn select_clause_result(clause: &str, results: Vec<GrantVerification>) -> GrantVerification {
    let selected = results
        .iter()
        .position(GrantVerification::verified)
        .unwrap_or(0);
    let mut result = results[selected].clone();
    result.clause = Some(clause.to_string());
    result.commitments = results
        .into_iter()
        .map(|candidate| GrantCommitmentVerification {
            commitment: candidate
                .commitment
                .unwrap_or_else(|| "unknown Commitment".into()),
            status: candidate.status,
            checks: candidate.checks,
        })
        .collect();
    result
}

/// Verify one local grant Commitment with expiry and revocation judged at `as_of`, the time an act
/// under it was recorded, not now. Read-only, like [`verify_grant`].
pub(crate) fn verify_commitment_as_of(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    commitment_cid: &Cid,
    as_of: DateTime<Utc>,
) -> FlowResult<GrantVerification> {
    verify_exact(
        root,
        records,
        commitment_cid,
        &commitment_cid.to_string(),
        GrantRead::AsOf(as_of),
    )
}

/// Inspect the exact grant with the same audit over the proposal's fold snapshot.
pub(super) fn inspect_grant(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    id: &Cid,
    device: &str,
) -> FlowResult<GrantVerification> {
    verify_exact(
        root,
        records,
        id,
        &id.to_string(),
        GrantRead::Proposal { device },
    )
}

fn verify_exact(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    commitment_cid: &Cid,
    display_id: &str,
    read: GrantRead<'_>,
) -> FlowResult<GrantVerification> {
    let commitment = records.iter().find_map(|(candidate, record)| match record {
        FlowRecord::Commitment(commitment) if candidate == commitment_cid => Some(commitment),
        _ => None,
    });
    verify_one(root, records, display_id, commitment, read)
}

enum GrantRead<'a> {
    Proposal { device: &'a str },
    CurrentCommitment,
    ClauseCandidate,
    AsOf(DateTime<Utc>),
}

fn verify_one(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    commitment_cid: &str,
    commitment: Option<&Commitment>,
    read: GrantRead<'_>,
) -> FlowResult<GrantVerification> {
    let as_of = match read {
        GrantRead::AsOf(time) => Some(time),
        GrantRead::CurrentCommitment | GrantRead::ClauseCandidate | GrantRead::Proposal { .. } => {
            None
        }
    };
    let at = as_of.unwrap_or_else(Utc::now);
    let words = commitment
        .and_then(|commitment| one_slot(&commitment.resource_spec.classified_as, WORDS_PREFIX));
    let clause_status = words.as_deref().map_or_else(
        || GrantClauseStatus::Unavailable("Commitment names no single words: clause CID".into()),
        |cid| {
            if cid.parse::<Cid>().is_err() {
                GrantClauseStatus::Unverifiable(format!(
                    "words clause `{cid}` is not a content identifier"
                ))
            } else if matches!(read, GrantRead::Proposal { .. }) {
                crate::covenant::grant::grant_clause_status_with(
                    root,
                    cid,
                    at,
                    actor::inspect_steward,
                )
            } else {
                grant_clause_status_as_of(root, cid, at)
            }
        },
    );
    let clause_unreadable = words.as_deref().is_some_and(|cid| {
        cid.parse::<Cid>().is_ok()
            && matches!(
                &clause_status,
                GrantClauseStatus::Unverifiable(_) | GrantClauseStatus::Unavailable(_)
            )
    });
    let current_device = match read {
        GrantRead::Proposal { device } => Ok(device.to_owned()),
        _ => current_device(),
    };
    let (envelope, runtime, revoked) = clause_identity(&clause_status).map_or_else(
        || {
            (
                Err("verified clause names no session".into()),
                Err("verified clause names no session".into()),
                Err("verified clause names no CID".into()),
            )
        },
        |clause| {
            let envelope_runtime = match read {
                GrantRead::Proposal { device } => {
                    session_envelope::inspect_envelope_runtime(&clause.session, device)
                }
                _ => session_envelope::envelope_runtime_on_this_device(&clause.session),
            };
            (
                envelope_runtime
                    .as_ref()
                    .map(|runtime| runtime.is_some())
                    .map_err(Clone::clone),
                envelope_runtime,
                grant_is_revoked_as_of(root, &clause.cid, as_of),
            )
        },
    );
    let mut result = audit(AuditInput {
        commitment_cid,
        commitment,
        words: words.as_deref(),
        clause_status: &clause_status,
        clause_unreadable,
        envelope,
        runtime,
        current_device,
        revoked,
        voided: commitment_cid
            .parse::<Cid>()
            .map(|cid| grant_is_voided(records, &cid))
            .map_err(|_| format!("Commitment `{commitment_cid}` is not a content identifier")),
    });
    result.commitment = Some(commitment_cid.to_string());
    result.clause = words;
    if matches!(
        read,
        GrantRead::CurrentCommitment | GrantRead::Proposal { .. }
    ) && result.verified()
    {
        if let (Some(commitment), GrantClauseStatus::Verified { clause, .. }) =
            (commitment, clause_status)
        {
            result.verified_bound = VerifiedGrantBound::current(clause, commitment, at);
        }
    }
    Ok(result)
}

fn verify_missing_clause_commitment(
    root: &Path,
    clause_cid: &str,
) -> FlowResult<GrantVerification> {
    let clause_status = grant_clause_status(root, clause_cid);
    let (envelope, runtime, revoked) = clause_identity(&clause_status).map_or_else(
        || {
            (
                Err("verified clause names no session".into()),
                Err("verified clause names no session".into()),
                Err("verified clause names no CID".into()),
            )
        },
        |clause| {
            let envelope_runtime =
                session_envelope::envelope_runtime_on_this_device(&clause.session);
            (
                envelope_runtime
                    .as_ref()
                    .map(|runtime| runtime.is_some())
                    .map_err(Clone::clone),
                envelope_runtime,
                grant_is_revoked(root, &clause.cid),
            )
        },
    );
    let mut result = audit(AuditInput {
        commitment_cid: "no Commitment names this clause",
        commitment: None,
        words: Some(clause_cid),
        clause_status: &clause_status,
        clause_unreadable: matches!(
            &clause_status,
            GrantClauseStatus::Unverifiable(_) | GrantClauseStatus::Unavailable(_)
        ),
        envelope,
        runtime,
        current_device: current_device(),
        revoked,
        voided: Ok(false),
    });
    result.clause = Some(clause_cid.to_string());
    Ok(result)
}

/// Read the flow log as bytes. Verification must not open the sidecar store because opening it
/// advances its verified-prefix cache; slice 1a's verifier is intentionally side-effect free.
pub(crate) fn read_records(root: &Path) -> FlowResult<Vec<(Cid, FlowRecord)>> {
    let path = root.join(".eprfs/status/flows.jsonl");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(FlowError::Read { path, source }),
    };
    Ok(decode_flow_records(&text)?)
}

fn clause_identity(status: &GrantClauseStatus) -> Option<&GrantClause> {
    match status {
        GrantClauseStatus::Verified { clause, .. } | GrantClauseStatus::Rejected { clause, .. } => {
            Some(clause)
        }
        _ => None,
    }
}

pub(crate) fn one_slot(slots: &[String], prefix: &str) -> Option<String> {
    let mut values = slots.iter().filter_map(|slot| slot.strip_prefix(prefix));
    let first = values.next()?;
    values.next().is_none().then(|| first.to_string())
}

pub(crate) fn current_device() -> Result<String, String> {
    let path = device_key::resolve_path()
        .map_err(|error| format!("cannot resolve device key: {error}"))?;
    device_key::DeviceKey::load(&path)
        .map(|key| key.did_key())
        .map_err(|error| format!("cannot read device key: {error}"))
}

#[cfg(test)]
mod tests;
