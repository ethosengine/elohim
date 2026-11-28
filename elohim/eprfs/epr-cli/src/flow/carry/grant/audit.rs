//! The ordered carry-grant audit. Keep existing checks stable; append new trust checks.

use std::collections::BTreeSet;

use chrono::DateTime;
use elohim_epr_rea::Commitment;

use super::{one_slot, GrantCheck, GrantVerification, PROJECT_PREFIX, REF_PREFIX, RUNNER_PREFIX};
use crate::covenant::{grant::GrantRule, GrantClauseStatus};

pub(super) struct AuditInput<'a> {
    pub commitment_cid: &'a str,
    pub commitment: Option<&'a Commitment>,
    pub words: Option<&'a str>,
    pub clause_status: &'a GrantClauseStatus,
    pub envelope: Result<bool, String>,
    pub runtime: Result<Option<String>, String>,
    pub current_device: Result<String, String>,
    pub revoked: Result<bool, String>,
}

pub(super) fn audit(input: AuditInput<'_>) -> GrantVerification {
    let mut checks = Vec::new();
    let push = |checks: &mut Vec<GrantCheck>, check, passed, detail: String| {
        checks.push(GrantCheck {
            check,
            passed,
            detail,
        });
    };
    push(
        &mut checks,
        "commitment exists",
        input.commitment.is_some(),
        input.commitment.map_or_else(
            || format!("{} is absent or is not a Commitment", input.commitment_cid),
            |_| input.commitment_cid.to_string(),
        ),
    );
    let classified = input.commitment.is_some_and(|commitment| {
        commitment
            .resource_spec
            .classified_as
            .iter()
            .any(|slot| slot == super::GRANT_CLASS)
    });
    push(
        &mut checks,
        "commitment is carry-grant@1",
        classified,
        if classified {
            super::GRANT_CLASS.into()
        } else {
            "resourceSpec.classifiedAs does not contain carry-grant@1".into()
        },
    );
    push(
        &mut checks,
        "words clause is named",
        input.words.is_some(),
        input.words.unwrap_or("no single words: entry").to_string(),
    );

    let (exists, verifies, kind, party, clause, validation) = match input.clause_status {
        GrantClauseStatus::Verified { clause, validation }
        | GrantClauseStatus::Rejected { clause, validation } => (
            true,
            true,
            true,
            Some(clause.party.as_str()),
            Some(clause),
            Some(validation),
        ),
        GrantClauseStatus::VerifiedOther { party, .. } => {
            (true, true, false, Some(party.as_str()), None, None)
        }
        GrantClauseStatus::Absent(reason) => {
            push(&mut checks, "clause exists", false, reason.clone());
            (false, false, false, None, None, None)
        }
        GrantClauseStatus::Unverifiable(reason) => {
            push(&mut checks, "clause exists", true, reason.clone());
            (true, false, false, None, None, None)
        }
        GrantClauseStatus::Unavailable(reason) => {
            push(&mut checks, "clause exists", false, reason.clone());
            (false, false, false, None, None, None)
        }
    };
    if !matches!(
        input.clause_status,
        GrantClauseStatus::Absent(_)
            | GrantClauseStatus::Unverifiable(_)
            | GrantClauseStatus::Unavailable(_)
    ) {
        push(
            &mut checks,
            "clause exists",
            exists,
            "Brit found the clause CID".into(),
        );
    }
    push(
        &mut checks,
        "clause verifies",
        verifies,
        if verifies {
            "Brit verified the signed covenant note".into()
        } else {
            "Brit did not return a verified clause".into()
        },
    );
    push(
        &mut checks,
        "clause is grantsCarry",
        kind,
        match input.clause_status {
            GrantClauseStatus::Verified { .. } | GrantClauseStatus::Rejected { .. } => {
                "grantsCarry".into()
            }
            GrantClauseStatus::VerifiedOther { kind, reason, .. } => {
                format!("kind={kind}: {reason}")
            }
            _ => "no verified clause kind".into(),
        },
    );
    let provider_matches = input
        .commitment
        .zip(party)
        .is_some_and(|(commitment, party)| commitment.provider.0 == party);
    push(
        &mut checks,
        "provider matches clause party",
        provider_matches,
        match (input.commitment, party) {
            (Some(commitment), Some(party)) => {
                format!("provider={} party={party}", commitment.provider.0)
            }
            _ => "provider or verified clause party is unavailable".into(),
        },
    );

    let envelope_passed = input.envelope.as_ref().is_ok_and(|exists| *exists);
    push(
        &mut checks,
        "clause session has an envelope on this device",
        envelope_passed,
        result_detail(&input.envelope, "envelope exists", "envelope is absent"),
    );
    let moored = input
        .runtime
        .as_ref()
        .is_ok_and(|runtime| runtime.as_deref() == Some("claude-code"));
    push(
        &mut checks,
        "clause session was moored here as claude-code",
        moored,
        match &input.runtime {
            Ok(Some(runtime)) => format!("runtime={runtime}"),
            Ok(None) => "the session's envelope on this device records no runtime".into(),
            Err(reason) => reason.clone(),
        },
    );

    let commitment_runner = input
        .commitment
        .and_then(|commitment| one_slot(&commitment.resource_spec.classified_as, RUNNER_PREFIX));
    let runner_matches = commitment_runner
        .as_deref()
        .zip(clause.map(|clause| clause.runner.as_str()))
        .is_some_and(|(commitment, clause)| commitment == clause);
    push(
        &mut checks,
        "clause runner matches commitment runner",
        runner_matches,
        format!(
            "commitment={} clause={}",
            commitment_runner.as_deref().unwrap_or("none"),
            clause.map_or("none", |clause| clause.runner.as_str())
        ),
    );
    let current_matches = input
        .current_device
        .as_ref()
        .ok()
        .zip(clause.map(|clause| clause.runner.as_str()))
        .is_some_and(|(device, runner)| device == runner);
    push(
        &mut checks,
        "clause runner is this device",
        current_matches,
        match (&input.current_device, clause) {
            (Ok(device), Some(clause)) => {
                format!("device={device} runner={}", clause.runner)
            }
            (Err(reason), _) => reason.clone(),
            _ => "verified grant runner is unavailable".into(),
        },
    );

    set_check(
        &mut checks,
        "projects match as sets",
        input.commitment,
        clause.map(|clause| (PROJECT_PREFIX, clause.projects.as_slice())),
    );
    set_check(
        &mut checks,
        "refs match as sets",
        input.commitment,
        clause.map(|clause| (REF_PREFIX, clause.refs.as_slice())),
    );

    let commitment_until = input
        .commitment
        .and_then(|commitment| commitment.valid_until.as_deref())
        .and_then(|time| DateTime::parse_from_rfc3339(time).ok());
    let validity_equal = commitment_until
        .zip(clause.map(|clause| clause.valid_until))
        .is_some_and(|(commitment, clause)| commitment == clause);
    push(
        &mut checks,
        "validUntil matches",
        validity_equal,
        match (commitment_until, clause) {
            (Some(commitment), Some(clause)) => format!(
                "commitment={} clause={}",
                commitment.to_rfc3339(),
                clause.valid_until.to_rfc3339()
            ),
            _ => "one side has no parseable validUntil".into(),
        },
    );
    let window_valid = validation.is_some_and(|validation| validation.validity.passed);
    push(
        &mut checks,
        "validity is at most 24 hours after validFrom",
        window_valid,
        validation.map_or_else(
            || "verified grant validity is unavailable".into(),
            |validation| validation.validity.detail.clone(),
        ),
    );
    let unexpired = validation.is_some_and(|validation| validation.unexpired.passed);
    push(
        &mut checks,
        "grant has not expired",
        unexpired,
        validation.map_or_else(
            || "verified grant validity is unavailable".into(),
            |validation| validation.unexpired.detail.clone(),
        ),
    );
    let not_revoked = input.revoked.as_ref().is_ok_and(|revoked| !*revoked);
    push(
        &mut checks,
        "no revokesClause names the grant clause",
        not_revoked,
        match input.revoked {
            Ok(false) => "no verified revocation names the clause".into(),
            Ok(true) => "a verified revocation names the clause".into(),
            Err(reason) => reason,
        },
    );
    validation_rule(
        &mut checks,
        "clause is signed by this device's brit key",
        validation.map(|validation| &validation.signer),
    );
    validation_rule(
        &mut checks,
        "clause payload has Brit grantsCarry shape",
        validation.map(|validation| &validation.payload),
    );
    validation_rule(
        &mut checks,
        "clause refs exclude dev and main",
        validation.map(|validation| &validation.shared_refs),
    );
    validation_rule(
        &mut checks,
        "clause party has standing on this device",
        validation.map(|validation| &validation.standing),
    );

    GrantVerification {
        status: if checks.iter().all(|check| check.passed) {
            "verified"
        } else {
            "failed"
        },
        commitment: None,
        clause: None,
        checks,
        commitments: Vec::new(),
    }
}

fn validation_rule(checks: &mut Vec<GrantCheck>, name: &'static str, rule: Option<&GrantRule>) {
    checks.push(GrantCheck {
        check: name,
        passed: rule.is_some_and(|rule| rule.passed),
        detail: rule.map_or_else(
            || "verified grantsCarry clause is unavailable".into(),
            |rule| rule.detail.clone(),
        ),
    });
}

fn slots(slots: &[String], prefix: &str) -> BTreeSet<String> {
    slots
        .iter()
        .filter_map(|slot| slot.strip_prefix(prefix).map(str::to_string))
        .collect()
}

fn set_check(
    checks: &mut Vec<GrantCheck>,
    name: &'static str,
    commitment: Option<&Commitment>,
    clause: Option<(&str, &[String])>,
) {
    let actual = commitment
        .zip(clause.as_ref())
        .map(|(commitment, (prefix, _))| slots(&commitment.resource_spec.classified_as, prefix));
    let expected = clause.map(|(_, values)| values.iter().cloned().collect::<BTreeSet<_>>());
    let passed = actual
        .as_ref()
        .zip(expected.as_ref())
        .is_some_and(|(a, e)| a == e);
    checks.push(GrantCheck {
        check: name,
        passed,
        detail: match (actual, expected) {
            (Some(actual), Some(expected)) => format!("commitment={actual:?} clause={expected:?}"),
            _ => "commitment or verified grantsCarry clause is unavailable".into(),
        },
    });
}

fn result_detail(result: &Result<bool, String>, yes: &str, no: &str) -> String {
    match result {
        Ok(true) => yes.into(),
        Ok(_) => no.into(),
        Err(reason) => reason.clone(),
    }
}
