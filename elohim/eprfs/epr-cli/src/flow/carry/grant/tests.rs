use chrono::{TimeDelta, Utc};
use elohim_epr_rea::{FlowEvent, Magnitude};

use super::*;
use crate::covenant::grant::{GrantRule, GrantValidation};

struct Case {
    commitment: Option<Commitment>,
    words: Option<String>,
    clause_status: GrantClauseStatus,
    clause_unreadable: bool,
    envelope: Result<bool, String>,
    runtime: Result<Option<String>, String>,
    current_device: Result<String, String>,
    revoked: Result<bool, String>,
    voided: Result<bool, String>,
}

impl Case {
    fn verified() -> Self {
        let valid_from = Utc::now().fixed_offset();
        let valid_until = valid_from + TimeDelta::hours(1);
        let clause = GrantClause {
            cid: "bafygrant".into(),
            session: "grant-session".into(),
            party: "human:matthew".into(),
            runner: "did:key:zRunner".into(),
            projects: vec!["eprfs".into(), "orchestrator".into()],
            refs: vec!["self/*".into()],
            valid_from,
            valid_until,
            agent_id: Some("11".repeat(32)),
            payload: serde_json::json!({
                "runner": "did:key:zRunner",
                "projects": ["eprfs", "orchestrator"],
                "refs": ["self/*"]
            }),
        };
        let commitment = Commitment {
            action: ReaVerb::Use,
            provider: AgentRef(clause.party.clone()),
            receiver: AgentRef("repo:ethosengine/elohim".into()),
            resource_spec: ResourceSpec {
                quantity: None,
                classified_as: vec![
                    GRANT_CLASS.into(),
                    format!("{RUNNER_PREFIX}{}", clause.runner),
                    format!("{PROJECT_PREFIX}eprfs"),
                    format!("{PROJECT_PREFIX}orchestrator"),
                    format!("{REF_PREFIX}self/*"),
                    format!("{WORDS_PREFIX}{}", clause.cid),
                ],
            },
            in_scope_of: elohim_epr::cid::compute_raw_cid(b"test repository scope"),
            valid_from: Some(valid_from.to_rfc3339()),
            valid_until: Some(valid_until.to_rfc3339()),
            state: CommitmentState::Active,
            satisfies: Vec::new(),
            bound: None,
        };
        Self {
            commitment: Some(commitment),
            words: Some(clause.cid.clone()),
            clause_status: GrantClauseStatus::Verified {
                clause,
                validation: valid_validation(),
            },
            clause_unreadable: false,
            envelope: Ok(true),
            runtime: Ok(Some("claude-code".into())),
            current_device: Ok("did:key:zRunner".into()),
            revoked: Ok(false),
            voided: Ok(false),
        }
    }

    fn clause_mut(&mut self) -> &mut GrantClause {
        match &mut self.clause_status {
            GrantClauseStatus::Verified { clause, .. } => clause,
            _ => panic!("test case must have a verified grant clause"),
        }
    }

    fn commitment_mut(&mut self) -> &mut Commitment {
        self.commitment.as_mut().expect("test commitment")
    }

    fn audit(&self) -> GrantVerification {
        audit(AuditInput {
            commitment_cid: "bafycommitment",
            commitment: self.commitment.as_ref(),
            words: self.words.as_deref(),
            clause_status: &self.clause_status,
            clause_unreadable: self.clause_unreadable,
            envelope: self.envelope.clone(),
            runtime: self.runtime.clone(),
            current_device: self.current_device.clone(),
            revoked: self.revoked.clone(),
            voided: self.voided.clone(),
        })
    }

    fn validation_mut(&mut self) -> &mut GrantValidation {
        match &mut self.clause_status {
            GrantClauseStatus::Verified { validation, .. } => validation,
            _ => panic!("test case must have a verified grant validation"),
        }
    }
}

fn passing(detail: &str) -> GrantRule {
    GrantRule {
        passed: true,
        unreadable: false,
        detail: detail.into(),
    }
}

fn valid_validation() -> GrantValidation {
    GrantValidation {
        signer: passing("fixture signer matches"),
        payload: passing("fixture payload matches"),
        shared_refs: passing("fixture refs are private"),
        standing: passing("fixture party stands"),
        validity: passing("fixture validity is bounded"),
        unexpired: passing("fixture grant is live"),
    }
}

fn assert_verified(case: &Case) {
    let result = case.audit();
    assert_eq!(result.status, "verified", "{:?}", result.checks);
    assert!(result.checks.iter().all(|check| check.passed));
}

fn assert_first_failure(case: &Case, expected: &str) {
    assert_first_failure_with_basis(case, expected, GrantCheckBasis::Content);
}

fn assert_first_failure_with_basis(case: &Case, expected: &str, expected_basis: GrantCheckBasis) {
    let result = case.audit();
    let failed = result
        .checks
        .iter()
        .find(|check| !check.passed)
        .unwrap_or_else(|| panic!("expected `{expected}` to fail: {:?}", result.checks));
    assert_eq!(failed.check, expected, "{:?}", result.checks);
    assert_eq!(failed.basis, expected_basis, "{:?}", result.checks);
    assert_eq!(result.status, "failed");
}

fn void_event(commitment: Cid, via: Option<&str>, voided_by: Option<&str>) -> (Cid, FlowRecord) {
    let mut classified_as = vec![
        "dev-landing:grant".into(),
        "reason:grant".into(),
        "measure:dev-landing@1".into(),
        "value:1".into(),
        "env:void=fixture failure".into(),
    ];
    if let Some(voided_by) = voided_by {
        classified_as.push(format!("env:voided_by={voided_by}"));
    }
    if let Some(via) = via {
        classified_as.push(format!("via:{via}"));
    }
    let record = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("human:verifier".into()),
        receiver: AgentRef("repo:ethosengine/elohim".into()),
        resource: commitment,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "dev-landing".into(),
        },
        process: None,
        in_scope_of: elohim_epr::cid::compute_raw_cid(b"test repository scope"),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: Utc::now().to_rfc3339(),
        classified_as,
    });
    (record.cid().expect("void event CID"), record)
}

fn assert_void_fails_grant_check(record: (Cid, FlowRecord)) {
    let commitment = elohim_epr::cid::compute_raw_cid(b"voided grant Commitment");
    let records = vec![record];
    assert!(grant_is_voided(&records, &commitment));
    let mut case = Case::verified();
    case.voided = Ok(grant_is_voided(&records, &commitment));
    assert_first_failure(&case, "no void names the Commitment");
}

#[test]
fn current_bound_requires_the_same_effective_start_in_both_records() {
    let mut case = Case::verified();
    let clause = case.clause_mut().clone();
    let at_start = clause.valid_from.with_timezone(&Utc);
    let commitment = case.commitment_mut();
    assert!(VerifiedGrantBound::current(clause.clone(), commitment, at_start).is_some());
    assert!(VerifiedGrantBound::current(
        clause.clone(),
        commitment,
        at_start - TimeDelta::seconds(1)
    )
    .is_none());
    for start in [
        None,
        Some("unknown".into()),
        Some((at_start + TimeDelta::seconds(1)).to_rfc3339()),
    ] {
        commitment.valid_from = start;
        assert!(VerifiedGrantBound::current(clause.clone(), commitment, at_start).is_none());
    }
}

#[test]
fn verify_grant_accepts_a_fully_consistent_grant() {
    let case = Case::verified();
    assert_verified(&case);
    assert_eq!(
        case.audit()
            .checks
            .iter()
            .map(|check| (check.check, check.voids))
            .collect::<Vec<_>>(),
        [
            ("commitment exists", false),
            ("commitment is carry-grant@1", false),
            ("words clause is named", false),
            ("clause exists", false),
            ("clause verifies", false),
            ("clause is grantsCarry", false),
            ("provider matches clause party", true),
            ("clause session has an envelope on this device", false),
            ("clause session has a supported grant runtime", false),
            ("clause runner matches commitment runner", true),
            ("clause runner is this device", false),
            ("projects match as sets", true),
            ("refs match as sets", true),
            ("validUntil matches", true),
            ("validity is at most 24 hours after validFrom", true),
            ("grant has not expired", false),
            ("no revokesClause names the grant clause", false),
            ("clause is signed by this device's brit key", false),
            ("clause payload has Brit grantsCarry shape", true),
            ("clause refs exclude dev and main", true),
            ("clause party has standing on this device", false),
            ("no void names the Commitment", false),
        ]
    );
}

#[test]
fn verify_grant_accepts_a_generation_two_clause_scope() {
    let mut case = Case::verified();
    case.clause_mut().session = "grant-session/generations/2".into();
    assert_verified(&case);
}

#[test]
fn clause_selection_uses_any_verified_commitment_and_reports_every_candidate() {
    let mut bad = Case::verified();
    bad.commitment_mut().provider = AgentRef("human:planted".into());
    let mut bad = bad.audit();
    bad.commitment = Some("bad-commitment".into());
    let mut good = Case::verified().audit();
    good.commitment = Some("good-commitment".into());

    let selected = select_clause_result("clause-cid", vec![bad, good]);
    assert_eq!(selected.status, "verified");
    assert_eq!(selected.commitment.as_deref(), Some("good-commitment"));
    assert_eq!(selected.commitments.len(), 2);
    assert_eq!(selected.commitments[0].status, "failed");
    assert_eq!(selected.commitments[1].status, "verified");
}

#[test]
fn verify_grant_checks_commitment_exists() {
    let mut case = Case::verified();
    case.commitment = None;
    assert_first_failure(&case, "commitment exists");
}

#[test]
fn verify_grant_checks_commitment_class() {
    let mut case = Case::verified();
    case.commitment_mut()
        .resource_spec
        .classified_as
        .retain(|slot| slot != GRANT_CLASS);
    assert_first_failure(&case, "commitment is carry-grant@1");
}

#[test]
fn verify_grant_checks_words_clause_is_named() {
    let mut case = Case::verified();
    case.words = None;
    assert_first_failure(&case, "words clause is named");
}

#[test]
fn verify_grant_checks_clause_exists() {
    let mut case = Case::verified();
    case.clause_status = GrantClauseStatus::Absent("absent fixture clause".into());
    assert_first_failure(&case, "clause exists");
}

#[test]
fn verify_grant_checks_clause_verifies() {
    let mut case = Case::verified();
    case.clause_status = GrantClauseStatus::Unverifiable("bad fixture signature".into());
    case.clause_unreadable = true;
    assert_first_failure_with_basis(&case, "clause verifies", GrantCheckBasis::Unreadable);
}

#[test]
fn verify_grant_marks_envelope_read_errors_unreadable() {
    let mut case = Case::verified();
    case.envelope = Err("fixture envelope store cannot be read".into());
    assert_first_failure_with_basis(
        &case,
        "clause session has an envelope on this device",
        GrantCheckBasis::Unreadable,
    );
}

#[test]
fn verify_grant_checks_clause_kind() {
    let mut case = Case::verified();
    case.clause_status = GrantClauseStatus::VerifiedOther {
        kind: "declaresPurpose".into(),
        party: "human:matthew".into(),
        reason: "fixture clause has the wrong kind".into(),
    };
    assert_first_failure(&case, "clause is grantsCarry");
}

#[test]
fn verify_grant_checks_provider_matches_party() {
    let mut case = Case::verified();
    case.commitment_mut().provider = AgentRef("human:someone-else".into());
    assert_first_failure(&case, "provider matches clause party");
}

#[test]
fn verify_grant_checks_session_envelope() {
    let mut case = Case::verified();
    case.envelope = Ok(false);
    assert_first_failure(&case, "clause session has an envelope on this device");
}

#[test]
fn verify_grant_checks_recording_runtime() {
    let mut case = Case::verified();
    for runtime in ["claude-code", "codex"] {
        case.runtime = Ok(Some(runtime.into()));
        assert_verified(&case);
    }
    for runtime in [None, Some("terminal"), Some("codex-agent")] {
        case.runtime = Ok(runtime.map(str::to_owned));
        assert_first_failure(&case, "clause session has a supported grant runtime");
    }
}

#[test]
fn verify_grant_checks_runner_matches_commitment() {
    let mut case = Case::verified();
    let runner = case
        .commitment_mut()
        .resource_spec
        .classified_as
        .iter_mut()
        .find(|slot| slot.starts_with(RUNNER_PREFIX))
        .expect("runner classification");
    *runner = format!("{RUNNER_PREFIX}did:key:zOther");
    assert_first_failure(&case, "clause runner matches commitment runner");
}

#[test]
fn verify_grant_checks_runner_is_current_device() {
    let mut case = Case::verified();
    case.current_device = Ok("did:key:zOther".into());
    assert_first_failure(&case, "clause runner is this device");
}

#[test]
fn verify_grant_checks_projects_as_sets() {
    let mut case = Case::verified();
    case.clause_mut().projects.push("app".into());
    assert_first_failure(&case, "projects match as sets");
}

#[test]
fn verify_grant_checks_refs_as_sets() {
    let mut case = Case::verified();
    case.clause_mut().refs.push("feature/*".into());
    assert_first_failure(&case, "refs match as sets");
}

#[test]
fn verify_grant_checks_valid_until_matches() {
    let mut case = Case::verified();
    let changed = case.clause_mut().valid_until + TimeDelta::minutes(1);
    case.clause_mut().valid_until = changed;
    assert_first_failure(&case, "validUntil matches");
}

#[test]
fn verify_grant_checks_twenty_four_hour_window() {
    let mut case = Case::verified();
    let changed = case.clause_mut().valid_from + TimeDelta::hours(25);
    case.clause_mut().valid_until = changed;
    case.commitment_mut().valid_until = Some(changed.to_rfc3339());
    case.validation_mut().validity = GrantRule {
        passed: false,
        unreadable: false,
        detail: "fixture validity exceeds 24 hours".into(),
    };
    assert_first_failure(&case, "validity is at most 24 hours after validFrom");
}

#[test]
fn verify_grant_checks_expiry() {
    let mut case = Case::verified();
    let changed = Utc::now().fixed_offset() - TimeDelta::minutes(1);
    case.clause_mut().valid_from = changed - TimeDelta::hours(1);
    case.clause_mut().valid_until = changed;
    case.commitment_mut().valid_from = Some((changed - TimeDelta::hours(1)).to_rfc3339());
    case.commitment_mut().valid_until = Some(changed.to_rfc3339());
    case.validation_mut().unexpired = GrantRule {
        passed: false,
        unreadable: false,
        detail: "fixture grant expired".into(),
    };
    assert_first_failure(&case, "grant has not expired");
}

#[test]
fn verify_grant_checks_revocation() {
    let mut case = Case::verified();
    case.revoked = Ok(true);
    assert_first_failure(&case, "no revokesClause names the grant clause");
}

#[test]
fn verify_grant_checks_void_last() {
    let mut case = Case::verified();
    case.voided = Ok(true);
    assert_first_failure(&case, "no void names the Commitment");
    assert_eq!(
        case.audit().checks.last().unwrap().check,
        "no void names the Commitment"
    );
}

#[test]
fn a_void_without_voided_by_still_fails_the_grant() {
    let commitment = elohim_epr::cid::compute_raw_cid(b"voided grant Commitment");
    assert_void_fails_grant_check(void_event(commitment, None, None));
}

#[test]
// This exercises the current event fold with sibling provenance; it is not a legacy decoder test.
fn a_void_folded_from_a_sibling_still_fails_the_grant() {
    let commitment = elohim_epr::cid::compute_raw_cid(b"voided grant Commitment");
    assert_void_fails_grant_check(void_event(
        commitment,
        Some("did:key:zSibling"),
        Some("sibling-verifier"),
    ));
}

#[test]
fn verify_grant_checks_repository_signer() {
    let mut case = Case::verified();
    case.validation_mut().signer = GrantRule {
        passed: false,
        unreadable: false,
        detail: "fixture clause was signed by a foreign key".into(),
    };
    assert_first_failure(&case, "clause is signed by this device's brit key");
}

#[test]
fn verify_grant_checks_brit_payload_shape() {
    let mut case = Case::verified();
    case.validation_mut().payload = GrantRule {
        passed: false,
        unreadable: false,
        detail: "fixture ref uses ?".into(),
    };
    assert_first_failure(&case, "clause payload has Brit grantsCarry shape");
}

#[test]
fn verify_grant_checks_shared_branches() {
    let mut case = Case::verified();
    case.validation_mut().shared_refs = GrantRule {
        passed: false,
        unreadable: false,
        detail: "fixture ref matches dev".into(),
    };
    assert_first_failure(&case, "clause refs exclude dev and main");
}

#[test]
fn verify_grant_checks_party_standing() {
    let mut case = Case::verified();
    case.validation_mut().standing = GrantRule {
        passed: false,
        unreadable: false,
        detail: "fixture party has no standing".into(),
    };
    assert_first_failure(&case, "clause party has standing on this device");
}

#[test]
fn verify_grant_marks_standing_read_errors_unreadable() {
    let mut case = Case::verified();
    case.validation_mut().standing = GrantRule {
        passed: false,
        unreadable: true,
        detail: "fixture actor log cannot be read".into(),
    };
    assert_first_failure_with_basis(
        &case,
        "clause party has standing on this device",
        GrantCheckBasis::Unreadable,
    );
}

fn bound_with_refs(refs: &[&str]) -> VerifiedGrantBound {
    VerifiedGrantBound {
        steward: "human:matthew".into(),
        runner: "did:key:zRunner".into(),
        projects: vec!["eprfs".into()],
        refs: refs.iter().map(|pattern| (*pattern).into()).collect(),
        valid_from: "2026-12-04T00:00:00+00:00".into(),
        valid_until: "2026-12-04T12:00:00+00:00".into(),
    }
}

#[test]
fn a_grant_ref_is_a_bare_branch_glob_and_a_heads_prefixed_ref_covers_nothing() {
    let posted = "refs/heads/self/carry-trial-6";

    // A bare branch glob, or the exact branch name, covers the posted branch.
    assert!(bound_with_refs(&["self/*"]).covers_ref(posted));
    assert!(bound_with_refs(&["self/carry-trial-6"]).covers_ref(posted));
    // The glob star also crosses a path separator.
    assert!(bound_with_refs(&["self/*"]).covers_ref("refs/heads/self/a/b"));

    // `covers_ref` strips `refs/heads/` from the posted ref only, so a pattern that still
    // carries `heads/` or `refs/heads/` is recorded without complaint and matches no branch.
    assert!(!bound_with_refs(&["heads/self/*"]).covers_ref(posted));
    assert!(!bound_with_refs(&["refs/heads/self/*"]).covers_ref(posted));
    assert!(!bound_with_refs(&["heads/self/carry-trial-6"]).covers_ref(posted));

    // An exact name is exact, and a different or longer branch is not covered.
    assert!(!bound_with_refs(&["self/carry-trial-6"]).covers_ref("refs/heads/self/carry-trial-7"));
    assert!(!bound_with_refs(&["self/carry-trial-6"]).covers_ref("refs/heads/self/carry-trial-6/x"));

    // Only a full branch ref is covered, whatever the pattern, and never dev or main.
    let everything = bound_with_refs(&["*"]);
    assert!(everything.covers_ref("refs/heads/feature/x"));
    assert!(!everything.covers_ref("refs/heads/dev"));
    assert!(!everything.covers_ref("refs/heads/main"));
    assert!(!everything.covers_ref("refs/tags/self/v1"));
    assert!(!everything.covers_ref("self/carry-trial-6"));
    assert!(!everything.covers_ref("refs/heads/"));
}

#[test]
fn jenkins_requires_explicit_service_scope_for_every_signed_project() {
    let scoped = "service:jenkins:gate-only:doorway".to_string();
    assert_eq!(
        service_projects(std::slice::from_ref(&scoped)),
        Some(vec!["doorway".into()])
    );
    for other in [
        "*",
        "doorway",
        "service:jenkins:publish:doorway",
        "service:jenkins:gate-only:*",
    ] {
        assert!(service_projects(&[scoped.clone(), other.into()]).is_none());
    }
}

#[test]
fn jenkins_observation_requires_the_pinned_runner_and_exact_branches() {
    let mut bound = bound_with_refs(&["review/topic"]);
    bound.projects = vec!["service:jenkins:gate-only:doorway".into()];
    assert_eq!(
        jenkins_projects(&bound, "did:key:zRunner"),
        Some(vec!["doorway".into()])
    );
    assert!(jenkins_projects(&bound, "did:key:zOther").is_none());
    for bad in ["*", "review/*", "dev", "main", "refs/heads/dev", ""] {
        bound.refs = vec!["review/topic".into(), bad.into()];
        assert!(jenkins_projects(&bound, "did:key:zRunner").is_none());
    }
}
