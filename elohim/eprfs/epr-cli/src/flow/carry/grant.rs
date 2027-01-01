//! Native carry-grant Commitments, crossings, and verification.
//!
//! Issuance appends one existing REA `Commitment`; verification derives a structured answer from
//! the flow store, Brit's signed covenant note, and the durable session envelope.
//! Verification is read-only by default. Only the explicit `--void-on-failure` path consumes a
//! failed result to append the observation, feedback, and crossing void.

use crate::flow::ledger_view::LocalFlowStore;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use chrono::{DateTime, SecondsFormat, Utc};
use cid::Cid;
use elohim_epr_rea::{
    AgentRef, Commitment, CommitmentState, FlowRecord, FlowStore, ReaVerb, ResourceSpec,
};
use serde::Serialize;

use crate::covenant::grant::{
    grant_clause_status_with, grant_is_revoked_with, grant_runtime, GrantSources,
};
use crate::covenant::{grant_clause_status, grant_is_revoked, GrantClause, GrantClauseStatus};
use crate::{actor, device_key, session_envelope};

use super::grant_end::ended_at;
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
    let mut store = LocalFlowStore::open(root)?.transaction()?;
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
    let mut store = LocalFlowStore::open(root)?.transaction()?;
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

pub(super) fn commitments_for_clause_in(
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

/// One refusal of a granted carry act: a closed code first, then what was found (C1 cut, N1).
fn refused(code: &str, detail: impl std::fmt::Display) -> FlowError {
    FlowError::InvalidArguments(format!("{code}: {detail}"))
}

impl VerifiedGrantBound {
    /// Whether the grant covers this gate project.
    pub(super) fn covers_project(&self, project: &str) -> bool {
        self.projects == ["*"] || self.projects.iter().any(|covered| covered == project)
    }

    /// Whether the grant covers this posted ref: a full branch ref, never dev or main, matched
    /// by one of the grant's ref patterns.
    pub(super) fn covers_ref(&self, git_ref: &str) -> bool {
        git_ref.strip_prefix("refs/heads/").is_some_and(|branch| {
            !branch.is_empty()
                && !matches!(branch, "dev" | "main")
                && self
                    .refs
                    .iter()
                    .any(|pattern| crate::covenant::glob_matches(pattern, branch))
        })
    }

    /// Refuse `project-outside-grant` when the grant does not cover the project.
    pub(super) fn require_project(&self, project: &str) -> FlowResult<()> {
        if self.covers_project(project) {
            Ok(())
        } else {
            Err(refused(
                "project-outside-grant",
                format!(
                    "the grant covers {}, not {project}",
                    self.projects.join(",")
                ),
            ))
        }
    }

    /// Whether the grant's runner is `me` and its steward is `steward`, the steward this device
    /// stands for on its pinned roster ([`pinned_steward`]). `carry show` and a granted claim
    /// make this one comparison (review N-B2).
    pub(super) fn signed_for(&self, me: &str, steward: &str) -> bool {
        self.runner == me && self.steward == steward
    }

    /// Refuse `expired` when a claim valid until `valid_until` (unix seconds) would outlive the
    /// grant. The claim is refused, never clamped (review N-B2).
    pub(super) fn require_until(&self, valid_until: u64) -> FlowResult<()> {
        let until = DateTime::parse_from_rfc3339(&self.valid_until)
            .map_err(|_| refused("grant-unverified", "the grant's validUntil does not parse"))?;
        if i64::try_from(valid_until).map_or(true, |claimed| claimed > until.timestamp()) {
            return Err(refused(
                "expired",
                format!(
                    "a claim valid until {} would outlive the grant, which ends at {}",
                    DateTime::<Utc>::from_timestamp(
                        i64::try_from(valid_until).unwrap_or(i64::MAX),
                        0
                    )
                    .map_or_else(|| valid_until.to_string(), |at| at.to_rfc3339()),
                    self.valid_until
                ),
            ));
        }
        Ok(())
    }

    /// Refuse `ref-outside-grant` when the grant does not cover the miss's posted ref.
    pub(super) fn require_ref(&self, git_ref: &str) -> FlowResult<()> {
        if self.covers_ref(git_ref) {
            Ok(())
        } else {
            Err(refused(
                "ref-outside-grant",
                format!(
                    "the miss was posted on {git_ref}; the grant covers {} and never dev or main",
                    self.refs.join(",")
                ),
            ))
        }
    }
}

/// The bound of the grant `commitment` that `runner` may act under now, verified exactly as
/// `epr flow carry verify-grant` verifies it. Each refusal is one line under a closed code:
/// `runner-mismatch`, `expired`, `revoked` or `grant-unverified` (C1 cut, N1).
pub(super) fn acting_bound(
    root: &Path,
    commitment: &str,
    runner: &str,
) -> FlowResult<VerifiedGrantBound> {
    let _: Cid = commitment.parse().map_err(|_| {
        FlowError::InvalidArguments(format!(
            "--grant `{commitment}` is not a content identifier"
        ))
    })?;
    let result = verify_grant(root, VerifyTarget::Commitment(commitment))?;
    let failed = |name: &str| {
        result
            .checks
            .iter()
            .find(|check| check.check == name && !check.passed)
    };
    if let Some(check) = failed("clause runner is this device")
        .filter(|check| check.basis == GrantCheckBasis::Content)
    {
        return Err(refused("runner-mismatch", &check.detail));
    }
    if let Some(check) = failed("grant has not expired") {
        return Err(refused("expired", &check.detail));
    }
    if let Some(check) = failed("no revokesClause names the grant clause") {
        return Err(refused("revoked", &check.detail));
    }
    if let Some(check) = result.checks.iter().find(|check| !check.passed) {
        return Err(refused(
            "grant-unverified",
            format!("`{}` failed: {}", check.check, check.detail),
        ));
    }
    let bound = result.verified_bound.ok_or_else(|| {
        refused(
            "grant-unverified",
            "the grant has no current verified bound (it is not yet in force)",
        )
    })?;
    if bound.runner != runner {
        return Err(refused(
            "runner-mismatch",
            format!("the grant names runner {}, not {runner}", bound.runner),
        ));
    }
    let until = DateTime::parse_from_rfc3339(&bound.valid_until)
        .map_err(|_| refused("grant-unverified", "the grant's validUntil does not parse"))?;
    if Utc::now() >= until {
        return Err(refused(
            "expired",
            format!("the grant ended at {}", bound.valid_until),
        ));
    }
    let key_file = device_key::resolve_path()
        .map_err(|error| refused("signer", format!("this device's key: {error}")))?;
    let (_, steward) =
        pinned_steward(root, runner, &key_file).map_err(|why| refused("signer", why))?;
    if !bound.signed_for(runner, &steward) {
        return Err(refused(
            "signer",
            format!(
                "the verified grant's steward {} differs from {steward}, whom this device stands for on its pinned roster",
                bound.steward
            ),
        ));
    }
    Ok(bound)
}

/// The steward this device (`me`, keyed by `key_file`) stands for on its roster in the checkout at
/// `root`, refused unless that roster's chain root is the root this device pinned. A granting
/// session's own human claim is not enough: `carry show` and a granted claim both read the steward
/// here and compare it with [`VerifiedGrantBound::signed_for`] (review N-B2).
pub(super) fn pinned_steward(
    root: &Path,
    me: &str,
    key_file: &Path,
) -> Result<(actor::StewardLineage, String), String> {
    let lineage = actor::steward_lineage(root, None, me, key_file)
        .map_err(|e| format!("cannot establish this device's roster standing: {e}"))?;
    if device_key::read_root_pin(key_file, &lineage.handle)
        .map_err(|e| e.to_string())?
        .as_deref()
        != Some(&lineage.chain_root)
    {
        return Err("the steward's roster root is unpinned or unreadable; `epr actor current --device` pins one that has no pin yet".into());
    }
    let steward = format!("human:{}", lineage.handle);
    Ok((lineage, steward))
}

/// The grant a carrier exception observation names (review N-B6): a carry-grant Commitment in
/// this fold whose verified grantsCarry clause names this device as its runner. It may have
/// expired or been revoked, since `carry-grant-expired@1` reports exactly that; it may not be
/// absent, of another kind, or another device's.
pub(super) fn require_observed_grant(root: &Path, grant: &str) -> FlowResult<()> {
    let result = verify_grant(root, VerifyTarget::Commitment(grant))?;
    for name in [
        "commitment exists",
        "commitment is carry-grant@1",
        "clause is grantsCarry",
        "clause runner matches commitment runner",
        "clause runner is this device",
    ] {
        match result.checks.iter().find(|check| check.check == name) {
            Some(check) if check.passed => {}
            Some(check) => {
                return Err(refused(
                    "grant-unverified",
                    format!("`{name}` failed for {grant}: {}", check.detail),
                ))
            }
            None => {
                return Err(refused(
                    "grant-unverified",
                    format!("`{name}` was not checked for {grant}"),
                ))
            }
        }
    }
    Ok(())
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
    session_standing(root, session).map_err(|refusal| {
        FlowError::InvalidArguments(match refusal {
            SessionRefusal::Envelope(reason) => format!(
                "--void-on-failure requires --session to name a live envelope on this device: {reason}"
            ),
            SessionRefusal::ActorSidecarAbsent => format!(
                "--void-on-failure requires session `{session}` to carry an actor claim; the actor sidecar is absent"
            ),
            SessionRefusal::NoActorClaim => format!(
                "--void-on-failure requires session `{session}` to carry an actor claim"
            ),
            SessionRefusal::ClaimUnreadable(error) => format!(
                "--void-on-failure could not read session `{session}`'s actor claim: {error}"
            ),
        })
    })
}

/// Why a session cannot act for this device, by the step that refused it.
#[derive(Debug)]
pub(crate) enum SessionRefusal {
    /// The envelope reader's own refusal: an invalid name, no envelope, a closed one, one bound
    /// to another device key, or one that could not be read.
    Envelope(String),
    /// The checkout has no actor sidecar, so no session here carries a claim.
    ActorSidecarAbsent,
    /// The session's envelope is live but it registered no actor claim.
    NoActorClaim,
    /// The actor sidecar could not be read.
    ClaimUnreadable(String),
}

impl SessionRefusal {
    /// The closed `carry answerer` reason (C1 cut, N5), or `None` when the refusal is a record
    /// this device could not read, which the answerer reports as an error rather than a reason.
    pub(crate) fn answerer_reason(&self) -> Option<&'static str> {
        match self {
            Self::Envelope(reason) => {
                if reason.starts_with("session-invalid") {
                    Some("session-invalid")
                } else if reason.starts_with("session-envelope-absent") {
                    Some("envelope-absent")
                } else if reason.starts_with("session-conflict") {
                    Some("other-device")
                } else if reason.contains("envelope-closed") {
                    Some("not-live")
                } else {
                    None
                }
            }
            Self::ActorSidecarAbsent => Some("actor-sidecar-absent"),
            Self::NoActorClaim => Some("no-actor-claim"),
            Self::ClaimUnreadable(_) => None,
        }
    }

    pub(crate) fn detail(&self) -> &str {
        match self {
            Self::Envelope(reason) | Self::ClaimUnreadable(reason) => reason,
            Self::ActorSidecarAbsent => "the actor sidecar is absent",
            Self::NoActorClaim => "the session registered no actor claim",
        }
    }
}

/// The one rule for a session that acts on this device's behalf without being its runner: a live
/// envelope bound to this device key, and an actor claim in this checkout. Shared by the
/// failure-void path and `carry answerer`. Returns this device's did.
pub(crate) fn session_standing(root: &Path, session: &str) -> Result<String, SessionRefusal> {
    let runner =
        session_envelope::require_live_on_this_device(session).map_err(SessionRefusal::Envelope)?;
    if !crate::flow::plane::actors_present(root) {
        return Err(SessionRefusal::ActorSidecarAbsent);
    }
    match actor::current_claim(root, session) {
        Ok(Some(_)) => Ok(runner),
        Ok(None) => Err(SessionRefusal::NoActorClaim),
        Err(error) => Err(SessionRefusal::ClaimUnreadable(error.to_string())),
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

// Brit has a closed grantsCarry payload. Reserve explicit project names in
// the signed clause for Jenkins observations. Never reinterpret a wildcard
// or a device grant as service authority, even if the runner pin matches.
fn service_projects(projects: &[String]) -> Option<Vec<String>> {
    if projects.is_empty() {
        return None;
    }
    projects
        .iter()
        .map(|project| {
            let name = project.strip_prefix("service:jenkins:gate-only:")?;
            (!name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)))
            .then(|| name.to_owned())
        })
        .collect()
}

/// Exact short branch names, never a pattern and never dev or main.
fn service_refs(refs: &[String]) -> bool {
    !refs.is_empty()
        && !refs.iter().any(|branch| {
            branch.is_empty()
                || matches!(branch.as_str(), "dev" | "main")
                || branch.starts_with("refs/")
                || branch.len() > 200
                || !branch
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
        })
}

/// What a service key may be granted. The issuer asks the reader's own rule, so it signs nothing
/// that [`jenkins_audit`] would refuse for its scope.
pub(crate) fn is_service_scope(projects: &[String], refs: &[String]) -> bool {
    service_refs(refs) && service_projects(projects).is_some()
}

fn jenkins_projects(bound: &VerifiedGrantBound, runner: &str) -> Option<Vec<String>> {
    if bound.runner != runner || !service_refs(&bound.refs) {
        return None;
    }
    service_projects(&bound.projects)
}

/// Observation only. No acting, voiding or admission API accepts this view.
pub(crate) fn jenkins_audit(
    root: &Path,
    raw: &str,
    runner: &str,
) -> FlowResult<(serde_json::Value, ExitCode)> {
    let cid = raw
        .parse::<Cid>()
        .map_err(|_| FlowError::InvalidArguments("expected grant CID".into()))?;
    let mut result = verify_exact(
        root,
        &read_records(root)?,
        &cid,
        raw,
        GrantRead::Jenkins(runner),
    )?;
    for check in &mut result.checks {
        if check.check == "clause runner is this device" {
            check.check = "clause runner matches pinned Jenkins service";
            check.detail = format!("pinned service runner={runner}");
        }
    }
    let projects = result
        .verified_bound
        .as_ref()
        .and_then(|bound| jenkins_projects(bound, runner));
    result.checks.push(GrantCheck {
        check: "current grant names only Jenkins gate-only projects and exact non-shared branches",
        passed: projects.is_some(),
        basis: GrantCheckBasis::Content,
        voids: false,
        detail: "requires a current, audited service bound".into(),
    });
    if projects.is_none() {
        result.status = "failed";
        result.verified_bound = None;
    }
    let mut view = serde_json::to_value(&result)?;
    if let Some(names) = projects {
        let bound = &mut view["verifiedBound"];
        bound["kind"] = "service-grant@1".into();
        bound["service"] = "service:jenkins".into();
        bound["mode"] = "gate-only".into();
        bound["projects"] = serde_json::json!(names);
    }
    Ok((view, result.exit_code()))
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
    Jenkins(&'a str),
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
        GrantRead::Jenkins(_)
        | GrantRead::CurrentCommitment
        | GrantRead::ClauseCandidate
        | GrantRead::Proposal { .. } => None,
    };
    let at = as_of.unwrap_or_else(Utc::now);
    let sources = if matches!(read, GrantRead::Proposal { .. }) {
        GrantSources::LocalProposal
    } else {
        GrantSources::Default
    };
    let words = commitment
        .and_then(|commitment| one_slot(&commitment.resource_spec.classified_as, WORDS_PREFIX));
    let clause_status = words.as_deref().map_or_else(
        || GrantClauseStatus::Unavailable("Commitment names no single words: clause CID".into()),
        |cid| {
            if cid.parse::<Cid>().is_err() {
                GrantClauseStatus::Unverifiable(format!(
                    "words clause `{cid}` is not a content identifier"
                ))
            } else {
                grant_clause_status_with(root, cid, at, sources)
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
        GrantRead::Jenkins(device) | GrantRead::Proposal { device } => Ok(device.to_owned()),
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
                    session_envelope::inspect_grant_envelope(&clause.session, device)
                }
                _ => session_envelope::grant_envelope_on_this_device(&clause.session),
            }
            .and_then(|binding| grant_runtime(clause, binding));
            (
                envelope_runtime
                    .as_ref()
                    .map(|runtime| runtime.is_some())
                    .map_err(Clone::clone),
                envelope_runtime,
                grant_is_revoked_with(root, &clause.cid, as_of, sources),
            )
        },
    );
    // A run that exited before the end keeps its answer; to act now, any end heard is in force.
    let taken_back = commitment_cid
        .parse::<Cid>()
        .ok()
        .and_then(|cid| ended_at(records, &cid))
        .is_some_and(|end| as_of.is_none_or(|time| time >= end));
    let revoked = if taken_back { Ok(true) } else { revoked };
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
        GrantRead::Jenkins(_) | GrantRead::CurrentCommitment | GrantRead::Proposal { .. }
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
            let envelope_runtime = session_envelope::grant_envelope_on_this_device(&clause.session)
                .and_then(|binding| grant_runtime(clause, binding));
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
    let path = crate::flow::plane::flows_path(root)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(FlowError::Read { path, source }),
    };
    Ok(crate::flow::ledger_view::decode(&text)?)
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
