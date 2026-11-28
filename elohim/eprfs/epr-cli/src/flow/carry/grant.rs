//! Native carry-grant Commitments and their read-only verifier.
//!
//! Issuance appends one existing REA `Commitment`; verification derives a structured answer from
//! the flow store, Brit's signed covenant note, and the durable session envelope.
//! The verifier has no writer. Slice 1b can consume its result to add revocation and observations
//! without changing any check here.

use std::path::Path;
use std::process::ExitCode;

use cid::Cid;
use elohim_epr_rea::{
    decode_flow_records, AgentRef, Commitment, CommitmentState, FlowRecord, FlowStore, ReaVerb,
    ResourceSpec, SidecarFlowStore,
};
use serde::Serialize;

use crate::covenant::{grant_clause_status, grant_is_revoked, GrantClause, GrantClauseStatus};
use crate::{device_key, session_envelope};

use crate::flow::{intend, repository_agent, repository_scope, FlowError, FlowResult};

mod audit;
use audit::{audit, AuditInput};

const GRANT_CLASS: &str = "carry-grant@1";
const RUNNER_PREFIX: &str = "runner:";
const PROJECT_PREFIX: &str = "project:";
const REF_PREFIX: &str = "ref:";
const WORDS_PREFIX: &str = "words:";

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
    store.append(commitment)?;
    Ok(commitment_cid.to_string())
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
pub(crate) enum VerifyTarget<'a> {
    Commitment(&'a str),
    Clause(&'a str),
}

/// One named audit result. Order is the audit order and therefore the text result's first failure.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GrantCheck {
    pub check: &'static str,
    pub passed: bool,
    pub detail: String,
}

/// Complete read-only result; slice 1b can consume this without changing the checks.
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
            let commitment = records.iter().find_map(|(candidate, record)| {
                (*candidate == cid).then(|| match record {
                    FlowRecord::Commitment(commitment) => Some(commitment.clone()),
                    _ => None,
                })?
            });
            verify_one(root, raw, commitment.as_ref())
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
                    });
                }
                return verify_missing_clause_commitment(root, clause);
            }
            let results = candidates
                .iter()
                .map(|(cid, commitment)| verify_one(root, cid, Some(commitment)))
                .collect::<FlowResult<Vec<_>>>()?;
            Ok(select_clause_result(clause, results))
        }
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

fn verify_one(
    root: &Path,
    commitment_cid: &str,
    commitment: Option<&Commitment>,
) -> FlowResult<GrantVerification> {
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
                grant_clause_status(root, cid)
            }
        },
    );
    let current_device = current_device();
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
        commitment_cid,
        commitment,
        words: words.as_deref(),
        clause_status: &clause_status,
        envelope,
        runtime,
        current_device,
        revoked,
    });
    result.commitment = Some(commitment_cid.to_string());
    result.clause = words;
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
        envelope,
        runtime,
        current_device: current_device(),
        revoked,
    });
    result.clause = Some(clause_cid.to_string());
    Ok(result)
}

/// Read the flow log as bytes. Verification must not open the sidecar store because opening it
/// advances its verified-prefix cache; slice 1a's verifier is intentionally side-effect free.
fn read_records(root: &Path) -> FlowResult<Vec<(Cid, FlowRecord)>> {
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

fn one_slot(slots: &[String], prefix: &str) -> Option<String> {
    let mut values = slots.iter().filter_map(|slot| slot.strip_prefix(prefix));
    let first = values.next()?;
    values.next().is_none().then(|| first.to_string())
}

fn current_device() -> Result<String, String> {
    let path = device_key::resolve_path()
        .map_err(|error| format!("cannot resolve device key: {error}"))?;
    device_key::DeviceKey::load(&path)
        .map(|key| key.did_key())
        .map_err(|error| format!("cannot read device key: {error}"))
}

#[cfg(test)]
mod tests;
