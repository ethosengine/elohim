//! `grantsCarry` issuance and the covenant half of grant verification.
//!
//! Brit owns the signed clause and its CID. This module adds the device-local admission rules,
//! then hands the verified clause view to the carry module for the native REA Commitment.

use std::path::Path;

use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use cid::Cid;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{Args, Brit, Clause, CovResult, GRANTS, REVOKES};
use crate::{device_key, flow};

/// The verified fields `verify-grant` compares with the native Commitment.
#[derive(Debug, Clone)]
pub(crate) struct GrantClause {
    pub cid: String,
    pub session: String,
    pub party: String,
    pub runner: String,
    pub projects: Vec<String>,
    pub refs: Vec<String>,
    pub valid_from: DateTime<FixedOffset>,
    pub valid_until: DateTime<FixedOffset>,
    /// None when the stored clause carries no `agentId`: the signer check then fails (without
    /// voiding, like any signer failure).
    pub agent_id: Option<String>,
    pub(crate) payload: Value,
}

impl TryFrom<Clause> for GrantClause {
    type Error = String;

    fn try_from(clause: Clause) -> Result<Self, Self::Error> {
        if clause.kind != GRANTS {
            return Err(format!(
                "clause {} is {}, not grantsCarry",
                clause.cid, clause.kind
            ));
        }
        let runner = clause
            .field("runner")
            .ok_or_else(|| format!("grantsCarry clause {} names no runner", clause.cid))?
            .to_string();
        let valid_until = clause
            .valid_until
            .ok_or_else(|| format!("grantsCarry clause {} carries no validUntil", clause.cid))?;
        let projects = clause.strings("projects");
        let refs = clause.strings("refs");
        Ok(Self {
            cid: clause.cid,
            session: clause.session,
            party: clause.party,
            runner,
            projects,
            refs,
            valid_from: clause.valid_from,
            valid_until,
            agent_id: clause.agent_id,
            payload: clause.payload,
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct GrantRule {
    pub passed: bool,
    pub unreadable: bool,
    pub detail: String,
}

impl GrantRule {
    fn from_result(result: CovResult<String>) -> Self {
        match result {
            Ok(detail) => Self {
                passed: true,
                unreadable: false,
                detail,
            },
            Err(detail) => Self {
                passed: false,
                unreadable: false,
                detail,
            },
        }
    }

    fn unreadable(detail: String) -> Self {
        Self {
            passed: false,
            unreadable: true,
            detail,
        }
    }
}

/// One reading of every signed-body admission rule. The same validator is used before recording,
/// while repairing, and whenever `verify-grant` reads a clause.
#[derive(Debug, Clone)]
pub(crate) struct GrantValidation {
    pub signer: GrantRule,
    pub payload: GrantRule,
    pub shared_refs: GrantRule,
    pub standing: GrantRule,
    pub validity: GrantRule,
    pub unexpired: GrantRule,
}

impl GrantValidation {
    pub(crate) fn admitted(&self) -> bool {
        [
            &self.signer,
            &self.payload,
            &self.shared_refs,
            &self.standing,
            &self.validity,
            &self.unexpired,
        ]
        .into_iter()
        .all(|rule| rule.passed)
    }

    fn require(&self) -> CovResult<()> {
        [
            &self.signer,
            &self.payload,
            &self.shared_refs,
            &self.standing,
            &self.validity,
            &self.unexpired,
        ]
        .into_iter()
        .find(|rule| !rule.passed)
        .map_or(Ok(()), |rule| Err(rule.detail.clone()))
    }
}

/// What Brit could establish about a clause CID, preserving absence vs unverifiability.
#[derive(Debug, Clone)]
pub(crate) enum GrantClauseStatus {
    Verified {
        clause: GrantClause,
        validation: GrantValidation,
    },
    Rejected {
        clause: GrantClause,
        validation: GrantValidation,
    },
    VerifiedOther {
        kind: String,
        party: String,
        reason: String,
    },
    Absent(String),
    Unverifiable(String),
    Unavailable(String),
}

/// The same closed set applies at issuance and after the recording session has ended.
pub(crate) fn supported_runtime(runtime: &str) -> bool {
    matches!(runtime, "claude-code" | "codex")
}

/// A new generation cannot lend its runtime to an earlier clause. The legacy Claude
/// standalone path predates the envelope requirement. Never extend it to Codex.
/// Open times have second precision, so even a fractional signature in that second
/// cannot establish that the envelope already existed.
pub(crate) fn grant_runtime(
    clause: &GrantClause,
    binding: Option<elohim_device_runtime::envelope::Envelope>,
) -> CovResult<Option<String>> {
    let Some(record) = binding else {
        return Ok(None);
    };
    if record.covenant_session() != clause.session {
        return Err("grantsCarry session generation differs from the signed clause".into());
    }
    if record.identity.runtime == "codex" {
        let opened = DateTime::parse_from_rfc3339(&record.opened_at)
            .map_err(|_| "grantsCarry cannot read Codex opening time")?;
        if opened.timestamp() >= clause.valid_from.timestamp() {
            return Err(
                "grantsCarry needs a Codex envelope opened before the clause signing second".into(),
            );
        }
    }
    Ok(Some(record.identity.runtime))
}

fn check_recording_runtime(
    session: &str,
    candidate: &GrantClause,
    runtime: &str,
    direct: bool,
) -> CovResult<()> {
    let binding = crate::session_envelope::grant_envelope_on_this_device(&candidate.session)?;
    let recorded = grant_runtime(candidate, binding)?;
    let live = crate::session::resolve();
    require_issuer(session, runtime, recorded.as_deref(), &live, direct, || {
        let home = std::env::var_os("CODEX_HOME").ok_or("Codex metadata unavailable")?;
        crate::session_attribution::codex_user_thread(Path::new(&home), session)
    })
}

// live_guard already checks checkout, liveness and process ownership. A shared runtime
// process may own many threads, so its PID alone cannot establish the issuing thread.
fn require_issuer(
    session: &str,
    runtime: &str,
    recorded: Option<&str>,
    live: &crate::session::SessionIdentity,
    direct: bool,
    user_thread: impl FnOnce() -> CovResult<bool>,
) -> CovResult<()> {
    if !supported_runtime(runtime) || recorded.is_some_and(|r| r != runtime) {
        return Err("grantsCarry requires a supported mooring matching its envelope".into());
    }
    if runtime == "codex" {
        if recorded.is_none()
            || live.runtime != runtime
            || live.source != crate::session::Source::RuntimeAncestor
            || live.session.as_deref() != Some(session)
        {
            return Err(
                "grantsCarry requires this live Codex session and its device envelope".into(),
            );
        }
        if !direct {
            return Err("grantsCarry needs --direct-steward-response only when the steward spoke directly in this main conversation. Never relay a grant through a task.".into());
        }
        if !user_thread()? {
            return Err("grantsCarry requires a main Codex user thread".into());
        }
    }
    Ok(())
}

/// The `--project` names that only a service key may be granted.
const SERVICE_SCOPE: &str = "service:";

/// The key a new grant names: this device's own, or the one service key given by `--service-key`.
///
/// A service key runs gates and is nobody: it is no device of any human here and does not sign
/// this repository's clauses. Every refusal is made before anything is signed.
fn grant_runner(root: &Path, signer: &str, args: &Args) -> CovResult<String> {
    let device = current_device()?;
    let Some(key) = args.service_key.as_deref() else {
        if args
            .projects
            .iter()
            .any(|project| project.starts_with(SERVICE_SCOPE))
        {
            return Err(
                "service key: a service: project needs --service-key DID; without it the grant \
                 would name this device"
                    .into(),
            );
        }
        return Ok(device);
    };
    if !args.direct_steward_response {
        return Err("service key: a grant to a service needs --direct-steward-response, and only when the steward spoke directly in this main conversation. Never relay a grant through a task.".into());
    }
    let core = did_bridge::codec::did_key_to_core32(key)
        .map_err(|error| format!("service key: `{key}` is no Ed25519 did:key: {error}"))?;
    elohim_epr_rea::refuse_degenerate_did_key("the service's", key)
        .map_err(|error| format!("service key: {error}"))?;
    if key == device {
        return Err("service key: it is this device's own key".into());
    }
    if let Some(human) = crate::actor::device_human(root, key)
        .map_err(|error| format!("service key: the rosters could not be read: {error}"))?
    {
        return Err(format!("service key: it is a device of human:{human}"));
    }
    let hex: String = core.iter().map(|byte| format!("{byte:02x}")).collect();
    if signer.eq_ignore_ascii_case(&hex) {
        return Err("service key: it is the key that signs this repository's clauses".into());
    }
    if !flow::carry::grant::is_service_scope(&args.projects, &args.refs) {
        return Err(
            "service key: it may be granted only --project service:jenkins:gate-only:<project>, \
             each by name, on exact --ref branch names"
                .into(),
        );
    }
    Ok(key.to_string())
}

pub(super) fn payload(
    root: &Path,
    session: &str,
    facet_session: &str,
    brit: &Brit,
    party: &str,
    quote: &str,
    args: &Args,
) -> CovResult<Value> {
    let valid_until = args
        .valid_until
        .as_deref()
        .ok_or("too long: grantsCarry requires --valid-until in the next 24 hours")?;
    let valid_until = DateTime::parse_from_rfc3339(valid_until)
        .map_err(|error| format!("--valid-until is not RFC3339: {error}"))?;
    let now = Utc::now();
    let agent_id = brit
        .repository_signer()?
        .ok_or("clause signer: this repository has no Brit agent key")?;
    let runner = grant_runner(root, &agent_id, args)?;
    let candidate = GrantClause {
        cid: "pending grantsCarry clause".into(),
        session: facet_session.into(),
        party: party.into(),
        runner: runner.clone(),
        projects: args.projects.clone(),
        refs: args.refs.clone(),
        valid_from: now.fixed_offset(),
        valid_until,
        agent_id: Some(agent_id),
        payload: json!({
            "runner": runner.clone(),
            "projects": args.projects,
            "refs": args.refs,
        }),
    };
    validate_grant_clause(root, brit, &candidate, now)?.require()?;
    let earlier = brit.list_kind(GRANTS).map_err(|reason| {
        format!("same words: earlier grantsCarry clauses could not be read: {reason}")
    })?;
    if earlier
        .iter()
        .any(|clause| clause.party == party && clause.quote.trim() == quote.trim())
    {
        return Err(
            "same words: grantsCarry renewal requires a quote not used by an earlier grant of this party on this device"
                .into(),
        );
    }
    let runtime = flow::participate::local_session_runtime(root, session)
        .map_err(|reason| format!("grantsCarry mooring could not be read: {reason}"))?
        .ok_or("grantsCarry requires a local session mooring")?;
    check_recording_runtime(session, &candidate, &runtime, args.direct_steward_response)?;
    Ok(json!({
        "runner": runner,
        "projects": args.projects,
        "refs": args.refs,
    }))
}

pub(super) fn recorded(root: &Path, stored: &Value) -> CovResult<Value> {
    let clause = GrantClause::try_from(Clause::parse(stored)?)?;
    let brit = Brit::resolve(root, &clause.session)?;
    validate_grant_clause(root, &brit, &clause, Utc::now())?
        .require()
        .map_err(|error| {
            format!(
                "stored grantsCarry clause {} failed its after-record check, so it has no Commitment: {error}",
                clause.cid
            )
        })?;
    let commitment = flow::carry::grant::write_commitment_once(root, &clause).map_err(|error| {
        format!(
            "stored grantsCarry clause {} but its Commitment write failed: {error}",
            clause.cid
        )
    })?;
    Ok(json!({
        "status": "recorded",
        "cid": clause.cid,
        "commitment": commitment,
        "clause": stored.get("clause").cloned().unwrap_or(Value::Null),
    }))
}

pub(super) fn repair(root: &Path, brit: &Brit, cid: &str) -> CovResult<Value> {
    parse_clause_cid(cid)?;
    let clause = GrantClause::try_from(brit.show(cid)?)?;
    validate_grant_clause(root, brit, &clause, Utc::now())?.require()?;
    if clause.runner != current_device()? {
        return Err(format!(
            "clause {cid} is not a grantsCarry clause of this device: runner is {}",
            clause.runner
        ));
    }
    // The revocation ended the Commitments that stood then, so one written now would have no end.
    if grant_is_revoked(root, cid)? {
        return Err(format!("grantsCarry clause {cid} is revoked"));
    }
    if let Some(commitment) =
        flow::carry::grant::commitment_for_clause(root, cid).map_err(|error| error.to_string())?
    {
        return Err(format!(
            "grantsCarry clause {cid} already has Commitment {commitment}"
        ));
    }
    let commitment = flow::carry::grant::write_commitment_once(root, &clause).map_err(|error| {
        format!("stored grantsCarry clause {cid} but its Commitment write failed: {error}")
    })?;
    Ok(json!({
        "status": "commitment-recorded",
        "cid": cid,
        "commitment": commitment,
    }))
}

/// Read one signed clause through Brit's verified/unverifiable boundary, judging expiry now.
pub(crate) fn grant_clause_status(root: &Path, cid: &str) -> GrantClauseStatus {
    grant_clause_status_as_of(root, cid, Utc::now())
}

/// [`grant_clause_status`] with expiry judged at `as_of` instead of now: a reader asking whether a
/// grant held when some act was recorded passes that act's own time.
pub(crate) fn grant_clause_status_as_of(
    root: &Path,
    cid: &str,
    as_of: DateTime<Utc>,
) -> GrantClauseStatus {
    grant_clause_status_with(root, cid, as_of, GrantSources::Default)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GrantSources {
    Default,
    LocalProposal,
}

impl GrantSources {
    fn brit(self, root: &Path) -> CovResult<Brit> {
        let mut brit = Brit::resolve(root, "")?;
        brit.local_objects_only = self == Self::LocalProposal;
        Ok(brit)
    }
}

pub(crate) fn grant_clause_status_with(
    root: &Path,
    cid: &str,
    as_of: DateTime<Utc>,
    sources: GrantSources,
) -> GrantClauseStatus {
    if let Err(error) = parse_clause_cid(cid) {
        return GrantClauseStatus::Unverifiable(error);
    }
    let brit = match sources.brit(root) {
        Ok(brit) => brit,
        Err(error) => return GrantClauseStatus::Unavailable(error),
    };
    let standing = match sources {
        GrantSources::Default => super::steward_standing,
        GrantSources::LocalProposal => crate::actor::inspect_steward,
    };
    match brit.show(cid) {
        Ok(clause) if clause.kind == GRANTS => match GrantClause::try_from(clause) {
            Ok(clause) => match validate_grant_clause_with(root, &brit, &clause, as_of, standing) {
                Ok(validation) if validation.admitted() => {
                    GrantClauseStatus::Verified { clause, validation }
                }
                Ok(validation) => GrantClauseStatus::Rejected { clause, validation },
                Err(error) => GrantClauseStatus::Unavailable(error),
            },
            Err(error) => GrantClauseStatus::Unverifiable(error),
        },
        Ok(clause) => GrantClauseStatus::VerifiedOther {
            reason: format!("clause {} is {}, not grantsCarry", clause.cid, clause.kind),
            kind: clause.kind,
            party: clause.party,
        },
        Err(error) if error.contains("unverifiable:") || error.contains("held:") => {
            GrantClauseStatus::Unverifiable(error)
        }
        Err(error) if error.contains("no covenant clause with cid") => {
            GrantClauseStatus::Absent(error)
        }
        Err(error) => GrantClauseStatus::Unavailable(error),
    }
}

fn parse_clause_cid(cid: &str) -> CovResult<Cid> {
    cid.parse()
        .map_err(|_| format!("clause `{cid}` is not a content identifier"))
}

fn validate_grant_clause(
    root: &Path,
    brit: &Brit,
    clause: &GrantClause,
    now: DateTime<Utc>,
) -> CovResult<GrantValidation> {
    validate_grant_clause_with(root, brit, clause, now, super::steward_standing)
}

fn validate_grant_clause_with(
    root: &Path,
    brit: &Brit,
    clause: &GrantClause,
    now: DateTime<Utc>,
    read_standing: fn(&Path, &str) -> CovResult<Option<String>>,
) -> CovResult<GrantValidation> {
    let repository_signer = brit.repository_signer()?;
    let signer = GrantRule::from_result(match (repository_signer, clause.agent_id.as_deref()) {
        (_, None) => Err("clause signer: the clause carries no agentId".into()),
        (Some(signer), Some(agent)) if signer == agent => {
            Ok(format!("agentId={agent} repositorySigner={signer}"))
        }
        (Some(signer), Some(agent)) => Err(format!(
            "clause signer: agentId={agent} repositorySigner={signer}"
        )),
        (None, Some(_)) => Err("clause signer: this repository has no Brit agent key".into()),
    });
    let payload = GrantRule::from_result(validate_brit_payload(clause));
    let shared_refs = GrantRule::from_result(
        if clause
            .refs
            .iter()
            .any(|pattern| glob_matches(pattern, "dev") || glob_matches(pattern, "main"))
        {
            Err(
                "shared branch: a grantsCarry ref may not match dev or main under '*' matching"
                    .into(),
            )
        } else {
            Ok("no ref glob matches dev or main".into())
        },
    );
    let standing = match read_standing(root, &clause.session) {
        Ok(standing) => GrantRule::from_result(match standing {
            Some(standing) if standing == clause.party => {
                Ok(format!("standing={standing} party={}", clause.party))
            }
            standing => Err(format!(
                "{} has no standing on this device (standing: {})",
                clause.party,
                standing.as_deref().unwrap_or("none")
            )),
        }),
        Err(error) => GrantRule::unreadable(format!("cannot read standing: {error}")),
    };
    let duration = clause.valid_until - clause.valid_from;
    let validity = GrantRule::from_result(
        (duration >= TimeDelta::zero() && duration <= TimeDelta::hours(24))
            .then(|| {
                format!(
                    "validFrom={} validUntil={}",
                    clause.valid_from.to_rfc3339(),
                    clause.valid_until.to_rfc3339()
                )
            })
            .ok_or_else(|| {
                "too long: grantsCarry validUntil must be at most 24 hours after validFrom".into()
            }),
    );
    let unexpired = GrantRule::from_result(
        (clause.valid_until.with_timezone(&Utc) > now)
            .then(|| format!("validUntil={}", clause.valid_until.to_rfc3339()))
            .ok_or_else(|| "expired: grantsCarry validUntil is not in the future".into()),
    );
    Ok(GrantValidation {
        signer,
        payload,
        shared_refs,
        standing,
        validity,
        unexpired,
    })
}

/// Mirror of Brit's `validate_grants_carry` because epr-cli deliberately does not depend on the
/// Brit submodule crate. Keep the closed payload contract byte-for-byte aligned with that source.
fn validate_brit_payload(clause: &GrantClause) -> CovResult<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct GrantsCarryPayload {
        runner: String,
        projects: Vec<String>,
        refs: Vec<String>,
    }

    if !clause.payload.is_object() {
        return Err("invalid grantsCarry payload: expected an object".into());
    }
    let payload: GrantsCarryPayload = serde_json::from_value(clause.payload.clone())
        .map_err(|error| format!("invalid grantsCarry payload: {error}"))?;
    if did_bridge::codec::did_key_to_core32(&payload.runner).is_err() {
        return Err(
            "invalid grantsCarry payload: runner must be an Ed25519 did:key:z with 32 key bytes"
                .into(),
        );
    }
    for (field, entries) in [("projects", &payload.projects), ("refs", &payload.refs)] {
        if entries.is_empty()
            || entries
                .iter()
                .any(|entry| entry.is_empty() || entry.contains(char::is_whitespace))
        {
            return Err(format!(
                "invalid grantsCarry payload: {field} must have at least one non-empty, whitespace-free entry"
            ));
        }
    }
    if payload.projects != ["*"] && payload.projects.iter().any(|project| project.contains('*')) {
        return Err(
            "invalid grantsCarry payload: projects may contain '*' only as the sole entry".into(),
        );
    }
    for pattern in &payload.refs {
        if pattern.starts_with("refs/") {
            return Err(
                "invalid grantsCarry payload: --ref matches the branch name after refs/heads/. \
                 Use --ref 'self/*' for refs/heads/self/* ('heads/self/*' matches refs/heads/heads/self/*)."
                    .into(),
            );
        }
        if pattern.contains(['?', '[', ']', '{', '}', '\\']) {
            return Err(
                "invalid grantsCarry payload: refs may use only '*' as a glob metacharacter".into(),
            );
        }
    }
    Ok("payload matches Brit grantsCarry shape".into())
}

/// Whether any verified revocation clause on this device names `cid`.
pub(crate) fn grant_is_revoked(root: &Path, cid: &str) -> CovResult<bool> {
    grant_is_revoked_as_of(root, cid, None)
}

/// Whether a verified revocation clause naming `cid` was recorded at or before `as_of` (any
/// recorded revocation when `as_of` is `None`). A revocation is a lawful end, so an act recorded
/// before it stays within the grant.
pub(crate) fn grant_is_revoked_as_of(
    root: &Path,
    cid: &str,
    as_of: Option<DateTime<Utc>>,
) -> CovResult<bool> {
    grant_is_revoked_with(root, cid, as_of, GrantSources::Default)
}

pub(crate) fn grant_is_revoked_with(
    root: &Path,
    cid: &str,
    as_of: Option<DateTime<Utc>>,
    sources: GrantSources,
) -> CovResult<bool> {
    let brit = sources.brit(root)?;
    Ok(brit.list_kind(REVOKES)?.iter().any(|clause| {
        clause.field("revokes") == Some(cid)
            && as_of.is_none_or(|as_of| clause.valid_from.with_timezone(&Utc) <= as_of)
    }))
}

fn current_device() -> CovResult<String> {
    let path = device_key::resolve_path()
        .map_err(|error| format!("cannot resolve device key: {error}"))?;
    device_key::DeviceKey::load(&path)
        .map(|key| key.did_key())
        .map_err(|error| format!("cannot read device key: {error}"))
}

/// `*` is the only metacharacter and spans any run of characters, including `/`.
pub(crate) fn glob_matches(pattern: &str, value: &str) -> bool {
    let pattern = pattern.as_bytes();
    let value = value.as_bytes();
    let (mut pi, mut vi) = (0, 0);
    let (mut star, mut after_star) = (None, 0);
    while vi < value.len() {
        if pi < pattern.len() && pattern[pi] == value[vi] {
            pi += 1;
            vi += 1;
        } else if pi < pattern.len() && pattern[pi] == b'*' {
            star = Some(pi);
            pi += 1;
            after_star = vi;
        } else if let Some(star_at) = star {
            pi = star_at + 1;
            after_star += 1;
            vi = after_star;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == b'*' {
        pi += 1;
    }
    pi == pattern.len()
}

#[cfg(test)]
mod tests {
    use super::{glob_matches, require_issuer};
    use crate::session::{SessionIdentity, Source};

    #[test]
    fn grants_carry_checks_live_thread_and_mooring_against_device_envelope() {
        let mut live = SessionIdentity {
            runtime: "codex".into(),
            session: Some("ours".into()),
            owner_pid: Some(1),
            owner_start_time: Some(2),
            source: Source::RuntimeAncestor,
        };
        let check = |session, runtime, envelope, live: &SessionIdentity, main| {
            require_issuer(session, runtime, envelope, live, true, || Ok(main))
        };
        let codex = Some("codex");
        assert!(require_issuer("ours", "codex", codex, &live, false, || Ok(true)).is_err());
        assert!(check("ours", "codex", codex, &live, true).is_ok());
        assert!(check("ours", "codex", codex, &live, false).is_err());
        assert!(check("borrowed", "codex", codex, &live, true).is_err());
        assert!(check("ours", "codex", None, &live, true).is_err());
        assert!(check("ours", "claude-code", codex, &live, true).is_err());
        assert!(check("ours", "codex", Some("claude-code"), &live, true).is_err());
        live.runtime = "terminal".into();
        assert!(check("ours", "codex", codex, &live, true).is_err());
        live.runtime = "codex".into();
        live.source = Source::Declared;
        assert!(check("ours", "codex", codex, &live, true).is_err());
    }

    #[test]
    fn carry_ref_glob_has_the_agreed_star_semantics() {
        assert!(glob_matches("*", "dev"));
        assert!(!glob_matches("self/*", "dev"));
        assert!(glob_matches("d*", "dev"));
        assert!(glob_matches("self/*/x", "self/a/b/x"));
        assert!(glob_matches("literal", "literal"));
        assert!(!glob_matches("literal", "literal/x"));
    }
}
