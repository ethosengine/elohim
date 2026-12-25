//! The carrier record: what the runner device's trusted carrier states about one carried run,
//! after the recipe exits, and how `admit-verdict` holds a granted verdict to it.
//!
//! **What it is and is not.** It is a statement by the runner device's trusted carrier, written to
//! the same flow log the recipe's user can append to. It binds a verdict to an exit the carrier
//! observed, a time the carrier observed it at, and the machinery that ran. It is NOT a boundary
//! against code that runs with the device user's rights: such code can append a record of this
//! shape too. That boundary is the recipe's envelope, not this command.
//! The record's `agentId` is recorded, not checked: until a verdict carries one, nothing ties a
//! carried verdict to the attestation's signer, which adds nothing to what code with the device
//! user's rights can already forge.
//!
//! **The producer contract (`epr flow carry record` writes it; held-tool-watch calls that verb
//! after every carried run it saw exit).** After the recipe exits, the carrier appends
//! one `Cite` on the carry claim's Commitment through the landing module's one event builder, as
//! the carry claim and the grant `Cite` are written: classified `dev-landing:carried`,
//! `reason:carried`, `measure:dev-landing@1`, and these `env:` slots, each at most once:
//!
//! | slot | | |
//! |---|---|---|
//! | `grant` | optional | the grant Commitment's CID; absent for an ungranted carry |
//! | `project` | required | the gate project |
//! | `closure` | required | the closure key the carrier recomputed on the trusted side |
//! | `inputsHash` | required at a zero exit with no `stopped`, else optional | the attestation body's `inputsHash` as the carrier read it after the exit |
//! | `commit` | required | the full commit id: the record's own slot, never inferred from the attestation, whose signed body does not carry it |
//! | `builtAt` | required at a zero exit with no `stopped`, else optional | RFC3339, the attestation body's `builtAt` as the carrier read it |
//! | `agentId` | required at a zero exit with no `stopped`, else optional | the attestation's signer key id as the carrier read it |
//! | `machinery` | required | `exec-root` or `candidate`: whose tree's gate machinery ran |
//! | `execRootCommit` | required for `exec-root` | the trusted tree's full commit id |
//! | `exitStatus` | required | the exit the carrier itself observed (also when it stopped the run) |
//! | `exitedAt` | required | RFC3339, when the carrier observed that exit, on its own clock |
//! | `stopped` | optional | the carrier itself stopped the run: `yield` (to a landing or an interactive gate), `switch-off` (a device switch or signal; or, for a run no session acknowledged, a halt or a revoked grant while it ran, or a halt, a grant that did not verify or either unreadable just before publication, so its result was withheld), `deadline` (the carry's own time was up; or, for a run no session acknowledged, its grant had ended) or `supervision` (a supervision failure); any other value is malformed |
//! | `notPublished` | optional | the run ended and the carrier published no verdict for it: `no-stage` (the run left no usable stage), `end-check` (the execution-root end check failed, so a green was withheld) or `publish-failed` (publication itself failed); absent on a published run; any other value is malformed |
//! | `acknowledged` | optional | `none`: no session acknowledged this run, which went ahead under its grant alone (steward ruling of 2026-12-25); any other value is malformed. Absent, the record does not say: an acknowledged run and every earlier record carry no such slot. No admission decision reads it |
//!
//! An optional slot that is present must still be well formed and given once. `stopped` is the
//! carrier's word, as forgeable as every other slot here, under the same non-boundary.
//!
//! **A carried run that leaves no record.** When the carrier cannot confirm the process exited, it
//! has no exit to state and writes no record. The retained carry claim still makes any verdict that
//! run left carried, and that verdict refuses `no-carrier-record`.
//!
//! It crosses as kind `carried` under `dev-landing@1`, so a sibling reads it with the fold's
//! `via:<runner>`, beside the verdict it vouches for.
//!
//! The record names the attestation by its signed body's own fields, not by a CID: `brit-build-ref
//! build get` prints the note's view (body, epoch, key, signature) and no CID, so the carrier
//! cannot read the `attestationId` that `put` printed, and the verdict's `attestationId` is
//! compared to nothing. A verdict agrees with a record when:
//! - the record's `closure` and its `inputsHash` both equal the requested closure (an
//!   `inputsHash` for another closure is the latest-put-wins case: the attestation the carrier
//!   read at that commit is another run's);
//! - the verdict's `observedAt` and the record's `builtAt` fall in the same whole second, both
//!   floored. `emitGateVerdict` (gate-evidence.mjs) writes `observedAt` as
//!   `new Date(builtAt).toISOString()` with the milliseconds stripped, while brit's `builtAt`
//!   keeps its sub-second digits, and so does the `observedAt` of a typed verdict;
//! - the verdict's `agentId` equals the record's, compared only when the verdict carries one: a
//!   `gate-verdict@1` carries none today, since `build put` prints a bare CID.
//!
//! **Pairing a verdict with one record among several for its closure.** A record with a non-zero
//! exit and no `stopped` refuses every verdict for that grant, project, closure and commit, and a
//! record naming the candidate's machinery refuses them all whether or not it was stopped. A
//! stopped record is the carrier's act, not evidence about the tree, so it does not refuse another
//! run's verdict, and it is kept out of the rule that agreeing records must agree on `exitedAt`:
//! a stopped record never counts as agreeing with any verdict. A `stopped` record may say exit 0
//! (a process can exit 0 as it is being stopped); it is refused like any other stopped record.
//! Otherwise the verdict pairs:
//! 1. with the records that ran to a zero exit and agree with it on every field above: the
//!    verdict is that run's, judged as of its `exitedAt`;
//! 2. else with a stopped record whose `builtAt` is in the same second as the verdict's
//!    `observedAt`: that verdict is the stopped run's, and refuses `carrier-stopped`;
//! 3. else, when a stopped record without a `builtAt` exists, with it: `carrier-stopped`;
//! 4. else it agrees with no record: `carrier-record-mismatch`.
//!
//! Clean pairing comes first because the carrier reads the attestation after every run and the
//! latest put wins: a stopped run that never reached its own put reads the previous put, so it can
//! carry exactly a clean run's `builtAt`, and pairing it first would refuse that clean run's
//! honest verdict. A stopped run that did put has its own `builtAt`, which no clean record shares.
//!
//! A carried verdict with no `observedAt` is refused (`no-recorded-time`). That also refuses an
//! honest run whose attestation read-back did not verify, so `emitGateVerdict` wrote none: fail
//! closed by design.

use crate::flow::ledger_view::LocalFlowStore;
use std::path::Path;

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord, FlowStore, ReaVerb};

use super::{env_values, AdmitRequest, VerdictSource};
use crate::flow::carry::grant::one_slot;
use crate::flow::intend::EventCommon;
use crate::flow::note::{MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::{
    head_commit_provenance, intend, note, repository_agent, repository_scope, via_device,
    FlowError, FlowResult,
};

pub(crate) const CARRIER_KIND: &str = "carried";
const LANDING_MEASURE: &str = "dev-landing@1";
const GRANT_SLOT: &str = "grant";
const PROJECT_SLOT: &str = "project";
const CLOSURE_SLOT: &str = "closure";
const INPUTS_HASH_SLOT: &str = "inputsHash";
const COMMIT_SLOT: &str = "commit";
const BUILT_AT_SLOT: &str = "builtAt";
const AGENT_ID_SLOT: &str = "agentId";
const MACHINERY_SLOT: &str = "machinery";
const EXEC_ROOT_COMMIT_SLOT: &str = "execRootCommit";
const EXIT_STATUS_SLOT: &str = "exitStatus";
const EXITED_AT_SLOT: &str = "exitedAt";
const STOPPED_SLOT: &str = "stopped";
const NOT_PUBLISHED_SLOT: &str = "notPublished";
const ACKNOWLEDGED_SLOT: &str = "acknowledged";
/// The only word `acknowledged` takes: an acknowledgement is never claimed here.
pub(crate) const ACKNOWLEDGED_NONE: &str = "none";
/// Allows small scheduling and clock-read jitter while refusing an exit the writer could not yet
/// have observed.
const MAX_EXITED_AT_FUTURE_SKEW_SECONDS: i64 = 30;

/// Whose gate machinery ran a carried gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Machinery {
    /// The trusted execution root at this commit.
    ExecRoot(String),
    /// The candidate's own tree.
    Candidate,
}

/// Why the carrier itself stopped a run: a closed set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stopped {
    Yield,
    SwitchOff,
    Deadline,
    Supervision,
}

impl Stopped {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "yield" => Self::Yield,
            "switch-off" => Self::SwitchOff,
            "deadline" => Self::Deadline,
            "supervision" => Self::Supervision,
            _ => return None,
        })
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Yield => "yield",
            Self::SwitchOff => "switch-off",
            Self::Deadline => "deadline",
            Self::Supervision => "supervision",
        }
    }
}

/// Why the carrier published no verdict for a run that ended: a closed set. A record carrying one
/// is never read as green, whatever its exit, and refuses the verdict it pairs with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotPublished {
    /// The run left no usable stage to publish.
    NoStage,
    /// The execution-root end check failed, so a green was withheld.
    EndCheck,
    /// Publication itself failed.
    PublishFailed,
}

impl NotPublished {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "no-stage" => Self::NoStage,
            "end-check" => Self::EndCheck,
            "publish-failed" => Self::PublishFailed,
            _ => return None,
        })
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::NoStage => "no-stage",
            Self::EndCheck => "end-check",
            Self::PublishFailed => "publish-failed",
        }
    }
}

/// Whether this run owes the three fields read from its gate attestation: only a zero exit the
/// carrier neither stopped nor left unpublished.
pub(crate) fn attestation_owed(
    exit_status: i32,
    stopped: Option<Stopped>,
    not_published: Option<NotPublished>,
) -> bool {
    exit_status == 0 && stopped.is_none() && not_published.is_none()
}

/// One well-formed carrier record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CarrierRecord {
    /// The carry claim's Commitment: the record's resource.
    pub carry: Cid,
    pub grant: Option<Cid>,
    pub project: String,
    pub closure: String,
    pub commit: String,
    /// The attestation body's `inputsHash` as the carrier read it; always present on a run that
    /// exited 0 unstopped.
    pub inputs_hash: Option<String>,
    /// The attestation body's `builtAt`; always present on a run that exited 0 unstopped.
    pub built_at: Option<DateTime<Utc>>,
    /// The attestation's signer key id; always present on a run that exited 0 unstopped.
    pub agent_id: Option<String>,
    pub machinery: Machinery,
    pub exit_status: i32,
    pub exited_at: DateTime<Utc>,
    pub stopped: Option<Stopped>,
    /// Why the carrier published no verdict for this run; `None` on a published run and on every
    /// record written before the slot existed.
    pub not_published: Option<NotPublished>,
    /// The record states that no session acknowledged the run. `false` states nothing.
    pub unacknowledged: bool,
}

impl CarrierRecord {
    /// A run the carrier neither stopped, saw fail nor left unpublished: the only kind that can
    /// admit.
    fn ran_clean(&self) -> bool {
        self.stopped.is_none() && self.not_published.is_none() && self.exit_status == 0
    }
}

/// Whether an event is a carrier record at all (its kind), before its slots are judged.
fn is_carrier_kind(event: &FlowEvent) -> bool {
    let slots = &event.classified_as;
    event.action == ReaVerb::Cite
        && one_slot(slots, MEASURE_SLOT_PREFIX).as_deref() == Some(LANDING_MEASURE)
        && one_slot(slots, REASON_SLOT_PREFIX).as_deref() == Some(CARRIER_KIND)
}

impl CarrierRecord {
    /// The producer's fixed-order environment. Every required slot occurs exactly once; each
    /// optional slot (`grant`, the three attestation fields, `execRootCommit`, `stopped`,
    /// `notPublished`, `acknowledged`) occurs once when present and not at all otherwise.
    pub(crate) fn env(&self) -> Vec<(String, String)> {
        let mut env = Vec::with_capacity(12);
        if let Some(grant) = &self.grant {
            env.push((GRANT_SLOT.to_string(), grant.to_string()));
        }
        env.extend([
            (PROJECT_SLOT.to_string(), self.project.clone()),
            (CLOSURE_SLOT.to_string(), self.closure.clone()),
        ]);
        if let Some(inputs_hash) = &self.inputs_hash {
            env.push((INPUTS_HASH_SLOT.to_string(), inputs_hash.clone()));
        }
        env.push((COMMIT_SLOT.to_string(), self.commit.clone()));
        if let Some(built_at) = self.built_at {
            env.push((BUILT_AT_SLOT.to_string(), stamp(built_at)));
        }
        if let Some(agent_id) = &self.agent_id {
            env.push((AGENT_ID_SLOT.to_string(), agent_id.clone()));
        }
        env.push((
            MACHINERY_SLOT.to_string(),
            match &self.machinery {
                Machinery::ExecRoot(_) => "exec-root".to_string(),
                Machinery::Candidate => "candidate".to_string(),
            },
        ));
        if let Machinery::ExecRoot(commit) = &self.machinery {
            env.push((EXEC_ROOT_COMMIT_SLOT.to_string(), commit.clone()));
        }
        env.extend([
            (EXIT_STATUS_SLOT.to_string(), self.exit_status.to_string()),
            (EXITED_AT_SLOT.to_string(), stamp(self.exited_at)),
        ]);
        if let Some(stopped) = self.stopped {
            env.push((STOPPED_SLOT.to_string(), stopped.word().to_string()));
        }
        if let Some(not_published) = self.not_published {
            env.push((
                NOT_PUBLISHED_SLOT.to_string(),
                not_published.word().to_string(),
            ));
        }
        if self.unacknowledged {
            env.push((ACKNOWLEDGED_SLOT.to_string(), ACKNOWLEDGED_NONE.to_string()));
        }
        env
    }

    /// One carrier record, or `Err` naming the first slot that is missing, repeated or malformed.
    /// A record never lets one of two values stand.
    pub(crate) fn parse(event: &FlowEvent) -> Result<Self, String> {
        let once = |name: &str| match env_values(event, name).as_slice() {
            [one] if !one.is_empty() => Ok((*one).to_string()),
            [] => Err(format!("carrier record names its {name}")),
            _ => Err(format!("carrier record names one {name}")),
        };
        let at_most_once = |name: &str| match env_values(event, name).as_slice() {
            [] => Ok(None),
            [one] if !one.is_empty() => Ok(Some((*one).to_string())),
            [_] => Err(format!("carrier record names its {name}")),
            _ => Err(format!("carrier record names one {name}")),
        };
        let stopped = at_most_once(STOPPED_SLOT)?
            .map(|raw| {
                Stopped::parse(&raw).ok_or_else(|| {
                    "carrier record's stopped is yield, switch-off, deadline or supervision"
                        .to_string()
                })
            })
            .transpose()?;
        let not_published = at_most_once(NOT_PUBLISHED_SLOT)?
            .map(|raw| {
                NotPublished::parse(&raw).ok_or_else(|| {
                    "carrier record's notPublished is no-stage, end-check or publish-failed"
                        .to_string()
                })
            })
            .transpose()?;
        let unacknowledged = match at_most_once(ACKNOWLEDGED_SLOT)?.as_deref() {
            None => false,
            Some(ACKNOWLEDGED_NONE) => true,
            Some(_) => return Err("carrier record's acknowledged is none".into()),
        };
        let exit_status: i32 = once(EXIT_STATUS_SLOT)?
            .parse()
            .map_err(|_| "carrier record's exitStatus is an integer".to_string())?;
        // The attestation's fields are owed only by a run that exited 0 and was not stopped.
        let owed = attestation_owed(exit_status, stopped, not_published);
        let attested = |name: &str| -> Result<Option<String>, String> {
            match at_most_once(name)? {
                None if owed => Err(format!("carrier record names its {name}")),
                value => Ok(value),
            }
        };
        let inputs_hash = attested(INPUTS_HASH_SLOT)?;
        let built_at = attested(BUILT_AT_SLOT)?
            .map(|raw| {
                DateTime::parse_from_rfc3339(&raw)
                    .map(|time| time.with_timezone(&Utc))
                    .map_err(|_| "carrier record's builtAt is RFC3339".to_string())
            })
            .transpose()?;
        let agent_id = attested(AGENT_ID_SLOT)?;
        let grant = match env_values(event, GRANT_SLOT).as_slice() {
            [] => None,
            [one] => Some(
                one.parse::<Cid>()
                    .map_err(|_| "carrier record's grant is a content identifier".to_string())?,
            ),
            _ => return Err("carrier record names one grant".into()),
        };
        let machinery = match (
            once(MACHINERY_SLOT)?.as_str(),
            env_values(event, EXEC_ROOT_COMMIT_SLOT).as_slice(),
        ) {
            ("exec-root", [commit]) if is_commit_id(commit) => {
                Machinery::ExecRoot((*commit).to_string())
            }
            ("exec-root", _) => {
                return Err("carrier record names one full execRootCommit".into());
            }
            ("candidate", []) => Machinery::Candidate,
            ("candidate", [commit]) if is_commit_id(commit) => Machinery::Candidate,
            ("candidate", _) => {
                return Err("carrier record names at most one full execRootCommit".into());
            }
            _ => return Err("carrier record's machinery is exec-root or candidate".into()),
        };
        Ok(Self {
            carry: event.resource,
            grant,
            project: once(PROJECT_SLOT)?,
            closure: once(CLOSURE_SLOT)?,
            commit: once(COMMIT_SLOT)?,
            inputs_hash,
            built_at,
            agent_id,
            machinery,
            exit_status,
            stopped,
            not_published,
            unacknowledged,
            exited_at: DateTime::parse_from_rfc3339(&once(EXITED_AT_SLOT)?)
                .map_err(|_| "carrier record's exitedAt is RFC3339".to_string())?
                .with_timezone(&Utc),
        })
    }
}

fn stamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

/// Build the one crossing event for `record`, including the runner device's standing
/// attribution. This is also the CLI's validation seam before it asks the writer to append.
pub(crate) fn build_event(
    root: &Path,
    record: &CarrierRecord,
    runner: &str,
) -> FlowResult<FlowRecord> {
    let receiver = repository_agent(root)?;
    let scope = repository_scope(root)?;
    let (author, _) = head_commit_provenance(root).ok_or_else(|| {
        FlowError::InvalidArguments(
            "cannot attribute carrier record: repository has no HEAD commit".into(),
        )
    })?;
    let attribution = note::resolve_runner_attribution(root, runner, &author);
    let provider = attribution
        .steward
        .clone()
        .unwrap_or_else(|| runner.to_string());
    let occurred_at = stamp(record.exited_at);
    Ok(carrier_event(
        record,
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

/// The record as its one event, through the landing module's one event builder: the seam both
/// `build_event` and the round-trip tests use, so the tests hold the bytes the writer appends.
fn carrier_event(record: &CarrierRecord, common: &EventCommon<'_>) -> FlowRecord {
    intend::event_record(
        CARRIER_KIND,
        ReaVerb::Cite,
        record.carry,
        Vec::new(),
        record.env(),
        common,
    )
}

fn event_env(event: &FlowEvent) -> Vec<&str> {
    event
        .classified_as
        .iter()
        .filter_map(|slot| slot.strip_prefix(crate::flow::note::ENV_SLOT_PREFIX))
        .collect()
}

/// Append one carrier record after proving its resource is the matching local carry claim.
/// An exact replay is a no-op; any other statement on that claim is refused before either statement
/// can be silently preferred.
pub(crate) fn write_record_once(
    root: &Path,
    record: &CarrierRecord,
    runner: &str,
) -> FlowResult<bool> {
    let now = Utc::now();
    if record.exited_at > now + TimeDelta::seconds(MAX_EXITED_AT_FUTURE_SKEW_SECONDS) {
        return Err(FlowError::InvalidArguments(format!(
            "carrier record exitedAt is more than {MAX_EXITED_AT_FUTURE_SKEW_SECONDS} seconds in the future of the writer's clock"
        )));
    }
    if record
        .built_at
        .is_some_and(|built_at| built_at > record.exited_at)
    {
        return Err(FlowError::InvalidArguments(
            "carrier record builtAt is later than exitedAt".into(),
        ));
    }
    intend::served_store_guard(root)?;
    let event = build_event(root, record, runner)?;
    let FlowRecord::Event(candidate) = &event else {
        unreachable!("intend::event_record always builds an event")
    };
    let mut store = LocalFlowStore::open(root)?.transaction()?;
    let records = store.records()?;
    let claim = records.iter().find_map(|(cid, existing)| match existing {
        FlowRecord::Commitment(commitment) if cid == &record.carry => {
            crate::flow::carry::is_carry_claim(commitment).then_some(commitment)
        }
        _ => None,
    });
    let Some(claim) = claim else {
        return Err(FlowError::InvalidArguments(format!(
            "cannot record carried run on {}: it is not a carry-claim Commitment in the local flow log",
            record.carry
        )));
    };
    let slots = &claim.resource_spec.classified_as;
    let claim_project = one_slot(slots, "project:");
    if claim_project.as_deref() != Some(record.project.as_str()) {
        return Err(FlowError::InvalidArguments(format!(
            "carrier record project `{}` differs from carry claim project `{}`",
            record.project,
            claim_project.as_deref().unwrap_or("<missing or ambiguous>")
        )));
    }
    let closure_prefix = format!("closure:{}=", record.project);
    let claim_closure = one_slot(slots, &closure_prefix);
    if claim_closure.as_deref() != Some(record.closure.as_str()) {
        return Err(FlowError::InvalidArguments(format!(
            "carrier record closure `{}` differs from carry claim closure `{}` for project `{}`",
            record.closure,
            claim_closure.as_deref().unwrap_or("<missing or ambiguous>"),
            record.project
        )));
    }
    let claim_miss = one_slot(slots, "miss:");
    let claim_commit = claim_miss
        .as_deref()
        .and_then(|miss| crate::flow::carry::miss_event_commit(&records, None, miss));
    if claim_commit != Some(record.commit.as_str()) {
        return Err(FlowError::InvalidArguments(format!(
            "carrier record commit `{}` differs from carry claim miss-event commit `{}`",
            record.commit,
            claim_commit.unwrap_or("<missing or ambiguous>")
        )));
    }
    if let Some(claimed) = claim_grant(&records, &record.carry)? {
        let named = record.grant.map(|grant| grant.to_string());
        if named.as_deref() != Some(claimed) {
            return Err(FlowError::InvalidArguments(format!(
                "carrier record grant `{}` differs from carry claim grant `{claimed}`",
                named.as_deref().unwrap_or("<none>")
            )));
        }
    }
    let mut replay = false;
    for (_, existing) in &records {
        let FlowRecord::Event(existing) = existing else {
            continue;
        };
        if existing.resource != record.carry || !is_carrier_kind(existing) {
            continue;
        }
        if event_env(existing) == event_env(candidate) {
            replay = true;
            continue;
        }
        return Err(FlowError::InvalidArguments(format!(
            "carrier record for {} already exists with different env",
            record.carry
        )));
    }
    if replay {
        return Ok(false);
    }
    store.append(event)?;
    Ok(true)
}

/// The grant this device's carry claim on `carry` was made under: the `env:grant` of its own
/// claim events naming that Commitment (C1 cut, N8). `None` for a claim made without a grant,
/// including every claim written before granted claims existed, whose records stay as they were.
fn claim_grant<'a>(records: &'a [(Cid, FlowRecord)], carry: &Cid) -> FlowResult<Option<&'a str>> {
    let carry = carry.to_string();
    let mut grants: Vec<&str> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event)
                if event.classified_as.first().map(String::as_str) == Some("dev-landing:carry")
                    && via_device(event).is_none()
                    && env_values(event, "commitment") == [carry.as_str()]
                    && env_values(event, "release").is_empty()
                    && env_values(event, "declined").is_empty() =>
            {
                Some(env_values(event, GRANT_SLOT))
            }
            _ => None,
        })
        .flatten()
        .collect();
    grants.sort_unstable();
    grants.dedup();
    match grants.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(one)),
        _ => Err(FlowError::InvalidArguments(format!(
            "carry claim {carry} names more than one grant; no carrier record can be checked against it"
        ))),
    }
}

/// `time` with its sub-second part dropped, the precision `emitGateVerdict` writes `observedAt` at
/// and the finest every kind of verdict keeps.
fn whole_second(time: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::from_timestamp(time.timestamp(), 0).unwrap_or(time)
}

/// A full Git object id (SHA-1 or SHA-256), lowercase hex.
fn is_commit_id(raw: &str) -> bool {
    matches!(raw.len(), 40 | 64)
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The carrier records the verdict's device wrote for this project, closure and commit.
pub(crate) struct CarrierScan {
    pub records: Vec<CarrierRecord>,
    /// Why each record that names this commit and closure but does not parse is malformed.
    pub malformed: Vec<String>,
}

fn from_source(event: &FlowEvent, request: &AdmitRequest<'_>, source: VerdictSource<'_>) -> bool {
    match (source, via_device(event)) {
        (VerdictSource::Own, None) => true,
        (VerdictSource::Own, Some(via)) => Some(via) == request.me,
        (VerdictSource::Device(device), Some(via)) => via == device,
        (VerdictSource::Device(_), None) => false,
    }
}

/// Every carrier record from the verdict's device that names this commit and closure, on the claim
/// asked about when the request names one. One that
/// names them but does not parse is kept as malformed, never ignored; a well-formed one for another
/// project is not this verdict's.
pub(crate) fn scan(
    records: &[(Cid, FlowRecord)],
    request: &AdmitRequest<'_>,
    source: VerdictSource<'_>,
) -> CarrierScan {
    let mut found = CarrierScan {
        records: Vec::new(),
        malformed: Vec::new(),
    };
    let names =
        |event: &FlowEvent, name: &str, value: &str| env_values(event, name).contains(&value);
    for (_, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        if !is_carrier_kind(event)
            || !from_source(event, request, source)
            || !names(event, COMMIT_SLOT, request.commit)
            || !names(event, CLOSURE_SLOT, request.closure)
            || request
                .carry
                .is_some_and(|carry| event.resource.to_string() != carry)
        {
            continue;
        }
        match CarrierRecord::parse(event) {
            Ok(parsed)
                if parsed.project == request.project
                    && parsed.closure == request.closure
                    && parsed.commit == request.commit =>
            {
                found.records.push(parsed);
            }
            Ok(_) => {}
            Err(why) => found.malformed.push(why),
        }
    }
    found
}

/// How the verdict stands against the carrier records for its grant.
pub(crate) enum Judgement {
    /// One record agrees with the verdict; the grant is judged as of its `exitedAt`.
    Agrees(DateTime<Utc>, String),
    None,
    Mismatch(Vec<String>),
    CandidateMachinery,
    ExitNonzero(i32),
    /// The verdict is a run the carrier itself stopped.
    Stopped(Stopped),
    /// The verdict is a run the carrier ended without publishing.
    NotPublished(NotPublished),
}

/// Judge the verdict against the records naming `grant`. Any record for this grant that says the
/// candidate's machinery ran, or saw a non-zero exit, refuses, whatever another record says.
pub(crate) fn judge(scan: &CarrierScan, grant: &Cid, verdict: &FlowEvent) -> Judgement {
    let named: Vec<&CarrierRecord> = scan
        .records
        .iter()
        .filter(|record| record.grant.as_ref() == Some(grant))
        .collect();
    if named.is_empty() {
        return if scan.records.is_empty() {
            Judgement::None
        } else {
            Judgement::Mismatch(vec!["carrier record names the verdict's grant".into()])
        };
    }
    // A record the carrier left unpublished (its end check failed, so its machinery reads as the
    // candidate's) speaks only for its own run: it is paired below, and never refuses a later
    // published run under the same grant.
    if named
        .iter()
        .any(|record| record.machinery == Machinery::Candidate && record.not_published.is_none())
    {
        return Judgement::CandidateMachinery;
    }
    // A stop is the carrier's act, not evidence about the tree: only an unstopped failure refuses
    // every run's verdict.
    if let Some(record) = named
        .iter()
        .find(|record| record.stopped.is_none() && record.exit_status != 0)
    {
        return Judgement::ExitNonzero(record.exit_status);
    }
    let stated = |name: &str| match env_values(verdict, name).as_slice() {
        [one] => Some((*one).to_string()),
        _ => None,
    };
    let carry = stated("carry");
    let agents = env_values(verdict, AGENT_ID_SLOT);
    // Unreadable here is judged by the caller (`no-recorded-time`), not as a mismatch.
    let observed = stated("observedAt")
        .and_then(|raw| DateTime::parse_from_rfc3339(&raw).ok())
        .map(|time| time.with_timezone(&Utc));
    let same_second = |record: &CarrierRecord| {
        observed
            .zip(record.built_at)
            .is_some_and(|(observed, built)| whole_second(observed) == whole_second(built))
    };
    let (stopped, clean): (Vec<&CarrierRecord>, Vec<&CarrierRecord>) =
        named.iter().partition(|record| record.stopped.is_some());
    let unpublished = || clean.iter().filter(|record| record.not_published.is_some());
    // 0. Same-run contradictions first (Codex, rev 2): a record that says this verdict's own run
    // (its attestation second, or its carry claim) was not published refuses before any clean
    // record is accepted, so a published candidate run labelled unpublished cannot borrow another
    // record's agreement to escape the candidate veto.
    // Run identity (coordinator ruling, rev 3): the carry claim when the verdict names one, else
    // the attestation second.
    let names_this_run = |record: &CarrierRecord| match carry.as_deref() {
        Some(carry) => carry == record.carry.to_string(),
        None => same_second(record),
    };
    if let Some(why) =
        unpublished().find_map(|record| record.not_published.filter(|_| names_this_run(record)))
    {
        return Judgement::NotPublished(why);
    }
    // 1. The runs that exited 0 and agree with the verdict on every field.
    let mut closest: Option<Vec<String>> = None;
    let mut agreeing = Vec::new();
    for record in clean.iter().filter(|record| record.ran_clean()) {
        let mut differs = Vec::new();
        if record.inputs_hash.as_deref() != Some(record.closure.as_str()) {
            differs.push(
                "the attestation the carrier read is for this closure (its inputsHash)".to_string(),
            );
        }
        // Compared only when the verdict states a signer; two signer slots never let one stand.
        if !agents.is_empty() && agents.as_slice() != [record.agent_id.as_deref().unwrap_or("")] {
            differs.push("carrier record names the verdict's agentId".to_string());
        }
        if observed.is_some() && !same_second(record) {
            differs.push("carrier record's builtAt is the verdict's observedAt".to_string());
        }
        // A carried verdict names its claim, because the watcher passes it to the publisher; and
        // every record here comes from a granted claim (it names this grant). So a verdict that
        // names no claim pairs with none: at another second it could otherwise borrow a clean
        // record's agreement (Codex follow-up on rev 3).
        match carry.as_deref() {
            // Ruled 2026-12-06: kept refused; admitting it as the device's own would let a carried
            // run drop its claim to escape the carrier checks. The text names that cause.
            None => differs.push(
                "the verdict names its carry claim (it names none, and a carrier record for this \
                 closure exists, so it is not admitted as an ordinary run either)"
                    .to_string(),
            ),
            Some(carry) if carry != record.carry.to_string() => {
                differs.push("carrier record is on the verdict's carry claim".to_string());
            }
            Some(_) => {}
        }
        if differs.is_empty() {
            agreeing.push(*record);
        } else if closest
            .as_ref()
            .is_none_or(|best| differs.len() < best.len())
        {
            closest = Some(differs);
        }
    }
    let Some(first) = agreeing.first() else {
        // 2. A stopped record naming this verdict's attestation second: the verdict is that run's.
        if let Some(why) = stopped
            .iter()
            .find_map(|record| record.stopped.filter(|_| same_second(record)))
        {
            return Judgement::Stopped(why);
        }
        // 3. A stopped run that read no attestation could be this verdict's run.
        if let Some(why) = stopped
            .iter()
            .find_map(|record| record.stopped.filter(|_| record.built_at.is_none()))
        {
            return Judgement::Stopped(why);
        }
        // A run the carrier ended without publishing that read no attestation could be this
        // verdict's run, as for a stop (one naming it was refused at 0).
        if let Some(why) = unpublished()
            .find_map(|record| record.not_published.filter(|_| record.built_at.is_none()))
        {
            return Judgement::NotPublished(why);
        }
        // 4. No record agrees.
        return Judgement::Mismatch(closest.unwrap_or_default());
    };
    // One claim cannot be both published and unpublished.
    if agreeing
        .iter()
        .any(|record| unpublished().any(|other| other.carry == record.carry))
    {
        return Judgement::Mismatch(vec![
            "carrier records agree on whether the run was published".into(),
        ]);
    }
    if agreeing
        .iter()
        .any(|record| record.exited_at != first.exited_at)
    {
        return Judgement::Mismatch(vec!["carrier records agree on exitedAt".into()]);
    }
    if stated("success").as_deref() != Some("true") {
        return Judgement::Mismatch(vec![
            "the verdict's success agrees with the carrier's zero exit".into(),
        ]);
    }
    let Machinery::ExecRoot(exec_root) = &first.machinery else {
        return Judgement::CandidateMachinery;
    };
    if agreeing
        .iter()
        .any(|record| record.machinery != first.machinery)
    {
        return Judgement::Mismatch(vec!["carrier records agree on execRootCommit".into()]);
    }
    Judgement::Agrees(first.exited_at, exec_root.clone())
}

/// The one grant the carrier records name, when a verdict names none: `Ok(None)` when no record
/// names a grant, `Err` when they name more than one.
pub(crate) fn record_grant(scan: &CarrierScan) -> Result<Option<Cid>, ()> {
    let mut grants = scan.records.iter().filter_map(|record| record.grant);
    let Some(first) = grants.next() else {
        return Ok(None);
    };
    if grants.any(|other| other != first) {
        return Err(());
    }
    Ok(Some(first))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use chrono::{TimeZone, Timelike};
    use elohim_epr_rea::{atom_cid, AgentRef, Magnitude};

    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
    const EXEC_ROOT: &str = "1123456789abcdef0123456789abcdef01234567";

    fn cid(seed: &str) -> Cid {
        atom_cid(&seed.to_string()).unwrap()
    }

    fn record(machinery: Machinery, grant: Option<Cid>) -> CarrierRecord {
        CarrierRecord {
            carry: cid("carry claim"),
            grant,
            project: "eprfs".into(),
            closure: "closure-a".into(),
            commit: COMMIT.into(),
            inputs_hash: Some("closure-a".into()),
            built_at: Some(
                Utc.with_ymd_and_hms(2026, 11, 29, 10, 20, 30)
                    .unwrap()
                    .with_nanosecond(123_456_000)
                    .unwrap(),
            ),
            agent_id: Some("agent-key".into()),
            machinery,
            exit_status: 0,
            exited_at: Utc
                .with_ymd_and_hms(2026, 11, 29, 10, 21, 31)
                .unwrap()
                .with_nanosecond(987_654_000)
                .unwrap(),
            stopped: None,
            not_published: None,
            unacknowledged: false,
        }
    }

    fn built(record: &CarrierRecord) -> FlowRecord {
        let receiver = AgentRef("repo:ethosengine/elohim".into());
        let scope = cid("scope");
        let attribution = note::resolve_runner_attribution(Path::new("."), "runner", "author");
        let provider = attribution
            .steward
            .clone()
            .unwrap_or_else(|| "runner".into());
        let occurred_at = stamp(record.exited_at);
        carrier_event(
            record,
            &EventCommon {
                provider: &provider,
                receiver: &receiver,
                scope: &scope,
                occurred_at: &occurred_at,
                unit_slot: None,
                attribution: &attribution,
            },
        )
    }

    fn event(record: &FlowRecord) -> &FlowEvent {
        let FlowRecord::Event(event) = record else {
            panic!("carrier builder returned a non-event")
        };
        event
    }

    #[test]
    fn constructor_round_trips_every_machinery_and_optional_grant_with_subseconds() {
        for machinery in [Machinery::Candidate, Machinery::ExecRoot(EXEC_ROOT.into())] {
            for grant in [None, Some(cid("grant"))] {
                let expected = record(machinery.clone(), grant);
                let built = built(&expected);
                assert_eq!(CarrierRecord::parse(event(&built)), Ok(expected));
            }
        }
    }

    #[test]
    // A carrier record written on this device before the notPublished slot existed (attempt 2's,
    // 2026-12-05): its bytes and CID are unchanged, and it parses exactly as it did, with no word.
    fn a_historical_record_keeps_its_cid_and_parses_without_a_not_published_word() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/carrier-record-before-not-published.json"
        ))
        .expect("fixture is JSON");
        let record: FlowRecord =
            serde_json::from_value(fixture["record"].clone()).expect("fixture is a flow record");
        assert_eq!(
            record.cid().expect("cid").to_string(),
            fixture["cid"].as_str().expect("cid string")
        );
        let parsed = CarrierRecord::parse(event(&record)).expect("parses as before");
        assert_eq!(parsed.not_published, None);
        assert!(!parsed.unacknowledged, "an earlier record states nothing");
        assert_eq!(parsed.exit_status, 0);
        assert!(parsed.ran_clean());
    }

    #[test]
    fn constructor_round_trips_every_not_published_word_and_its_absence() {
        for not_published in [
            None,
            Some(NotPublished::NoStage),
            Some(NotPublished::EndCheck),
            Some(NotPublished::PublishFailed),
        ] {
            if let Some(word) = not_published {
                assert_eq!(NotPublished::parse(word.word()), Some(word));
            }
            for attested in [false, true] {
                let mut expected =
                    record(Machinery::ExecRoot(EXEC_ROOT.into()), Some(cid("grant")));
                expected.not_published = not_published;
                if !attested && not_published.is_some() {
                    expected.inputs_hash = None;
                    expected.built_at = None;
                    expected.agent_id = None;
                }
                let built = built(&expected);
                assert_eq!(
                    env_values(event(&built), NOT_PUBLISHED_SLOT).len(),
                    usize::from(not_published.is_some()),
                    "absent on a published record"
                );
                let parsed = CarrierRecord::parse(event(&built)).expect("parses");
                assert_eq!(parsed.ran_clean(), not_published.is_none());
                assert_eq!(parsed, expected);
            }
        }
        assert_eq!(NotPublished::parse("skipped"), None);
    }

    #[test]
    fn a_record_says_that_nobody_acknowledged_it_or_says_nothing() {
        let mut expected = record(Machinery::ExecRoot(EXEC_ROOT.into()), Some(cid("grant")));
        assert!(env_values(event(&built(&expected)), ACKNOWLEDGED_SLOT).is_empty());
        expected.unacknowledged = true;
        let built = built(&expected);
        assert_eq!(
            env_values(event(&built), ACKNOWLEDGED_SLOT),
            [ACKNOWLEDGED_NONE]
        );
        let parsed = CarrierRecord::parse(event(&built)).expect("parses");
        assert!(parsed.ran_clean(), "it changes no reading of the run");
        assert_eq!(parsed, expected);

        // No record can claim an acknowledgement, and none lets one of two values stand.
        let none = format!("env:{ACKNOWLEDGED_SLOT}={ACKNOWLEDGED_NONE}");
        for slots in [
            vec![format!("env:{ACKNOWLEDGED_SLOT}=session")],
            vec![format!("env:{ACKNOWLEDGED_SLOT}=")],
            vec![none.clone(), none.clone()],
        ] {
            let mut claimed = event(&built).clone();
            claimed.classified_as.retain(|slot| slot != &none);
            claimed.classified_as.extend(slots);
            assert!(CarrierRecord::parse(&claimed).is_err());
        }
    }

    #[test]
    fn constructor_round_trips_every_stop_word_with_optional_attestation_and_exit() {
        for stopped in [
            Stopped::Yield,
            Stopped::SwitchOff,
            Stopped::Deadline,
            Stopped::Supervision,
        ] {
            assert_eq!(Stopped::parse(stopped.word()), Some(stopped));
            for exit_status in [0, -15] {
                for attested in [false, true] {
                    let mut expected =
                        record(Machinery::ExecRoot(EXEC_ROOT.into()), Some(cid("grant")));
                    expected.exit_status = exit_status;
                    expected.stopped = Some(stopped);
                    if !attested {
                        expected.inputs_hash = None;
                        expected.built_at = None;
                        expected.agent_id = None;
                    }
                    let built = built(&expected);
                    assert_eq!(CarrierRecord::parse(event(&built)), Ok(expected));
                }
            }
        }
    }

    #[test]
    fn constructor_accepts_independent_optional_attestation_fields_when_not_owed() {
        for stopped in [None, Some(Stopped::Deadline)] {
            for mask in 0_u8..8 {
                let mut expected = record(Machinery::Candidate, None);
                expected.exit_status = if stopped.is_some() { 0 } else { 1 };
                expected.stopped = stopped;
                if mask & 1 == 0 {
                    expected.inputs_hash = None;
                }
                if mask & 2 == 0 {
                    expected.built_at = None;
                }
                if mask & 4 == 0 {
                    expected.agent_id = None;
                }
                let built = built(&expected);
                assert_eq!(CarrierRecord::parse(event(&built)), Ok(expected));
            }
        }
    }

    #[test]
    fn constructor_refuses_each_missing_attestation_field_when_it_is_owed() {
        for missing in [INPUTS_HASH_SLOT, BUILT_AT_SLOT, AGENT_ID_SLOT] {
            let mut incomplete = record(Machinery::Candidate, None);
            match missing {
                INPUTS_HASH_SLOT => incomplete.inputs_hash = None,
                BUILT_AT_SLOT => incomplete.built_at = None,
                AGENT_ID_SLOT => incomplete.agent_id = None,
                _ => unreachable!(),
            }
            let built = built(&incomplete);
            assert_eq!(
                CarrierRecord::parse(event(&built)),
                Err(format!("carrier record names its {missing}"))
            );
        }
    }

    #[test]
    fn constructor_writes_each_environment_slot_exactly_once() {
        for machinery in [Machinery::Candidate, Machinery::ExecRoot(EXEC_ROOT.into())] {
            for grant in [None, Some(cid("grant"))] {
                for stopped in [None, Some(Stopped::Supervision)] {
                    let grant_present = grant.is_some();
                    let mut record = record(machinery.clone(), grant);
                    record.stopped = stopped;
                    let built = built(&record);
                    let event = event(&built);
                    let expected = [
                        (GRANT_SLOT, grant_present),
                        (PROJECT_SLOT, true),
                        (CLOSURE_SLOT, true),
                        (INPUTS_HASH_SLOT, true),
                        (COMMIT_SLOT, true),
                        (BUILT_AT_SLOT, true),
                        (AGENT_ID_SLOT, true),
                        (MACHINERY_SLOT, true),
                        (
                            EXEC_ROOT_COMMIT_SLOT,
                            matches!(&machinery, Machinery::ExecRoot(_)),
                        ),
                        (EXIT_STATUS_SLOT, true),
                        (EXITED_AT_SLOT, true),
                        (STOPPED_SLOT, stopped.is_some()),
                    ];
                    for (name, present) in expected {
                        assert_eq!(
                            env_values(event, name).len(),
                            usize::from(present),
                            "slot {name}"
                        );
                    }

                    if stopped.is_some() {
                        let mut duplicated = event.clone();
                        duplicated
                            .classified_as
                            .push(format!("env:{STOPPED_SLOT}=yield"));
                        assert_eq!(
                            CarrierRecord::parse(&duplicated),
                            Err("carrier record names one stopped".into())
                        );
                    }
                }
            }
        }
    }

    fn verdict(record: &CarrierRecord, grant: Cid) -> FlowEvent {
        FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("runner".into()),
            receiver: AgentRef("repo:ethosengine/elohim".into()),
            resource: cid("verdict resource"),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "dev-landing".into(),
            },
            process: None,
            in_scope_of: cid("scope"),
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            occurred_at: "2026-11-29T10:21:31Z".into(),
            classified_as: vec![
                "run:observation".into(),
                ".".into(),
                "reason:verdict".into(),
                "measure:gate-verdict@1".into(),
                "value:1".into(),
                format!("env:project={}", record.project),
                format!("env:closure={}", record.closure),
                format!("env:commit={}", record.commit),
                "env:success=true".into(),
                format!("env:grant={grant}"),
                format!("env:carry={}", record.carry),
                format!(
                    "env:agentId={}",
                    record.agent_id.as_deref().unwrap_or_default()
                ),
                "env:observedAt=2026-11-29T10:20:30Z".into(),
            ],
        }
    }

    #[test]
    fn judge_agrees_with_exec_root_and_refuses_candidate_machinery() {
        let grant = cid("grant");
        let exec = record(Machinery::ExecRoot(EXEC_ROOT.into()), Some(grant));
        let scan = CarrierScan {
            records: vec![exec.clone()],
            malformed: Vec::new(),
        };
        assert!(matches!(
            judge(&scan, &grant, &verdict(&exec, grant)),
            Judgement::Agrees(at, root) if at == exec.exited_at && root == EXEC_ROOT
        ));

        let candidate = record(Machinery::Candidate, Some(grant));
        let scan = CarrierScan {
            records: vec![candidate.clone()],
            malformed: Vec::new(),
        };
        assert!(matches!(
            judge(&scan, &grant, &verdict(&candidate, grant)),
            Judgement::CandidateMachinery
        ));
    }

    /// A typed verdict keeps `builtAt` whole and an untyped one cuts it to the second. Both name
    /// the run, whether it finished clean or was stopped; the seconds either side do not.
    #[test]
    fn judge_pairs_a_verdict_with_a_run_by_the_second_at_either_precision() {
        let grant = cid("grant");
        let clean = record(Machinery::ExecRoot(EXEC_ROOT.into()), Some(grant));
        let mut stopped = clean.clone();
        stopped.stopped = Some(Stopped::Deadline);
        let judged = |record: &CarrierRecord, observed: &str| {
            let mut verdict = verdict(record, grant);
            verdict
                .classified_as
                .retain(|slot| !slot.starts_with("env:observedAt="));
            verdict
                .classified_as
                .push(format!("env:observedAt={observed}"));
            let scan = CarrierScan {
                records: vec![record.clone()],
                malformed: Vec::new(),
            };
            judge(&scan, &grant, &verdict)
        };
        for same in ["2026-11-29T10:20:30Z", "2026-11-29T10:20:30.123456Z"] {
            assert!(
                matches!(judged(&clean, same), Judgement::Agrees(..)),
                "{same}"
            );
            assert!(
                matches!(
                    judged(&stopped, same),
                    Judgement::Stopped(Stopped::Deadline)
                ),
                "{same}"
            );
        }
        for other in ["2026-11-29T10:20:29.999Z", "2026-11-29T10:20:31Z"] {
            for record in [&clean, &stopped] {
                assert!(
                    matches!(judged(record, other), Judgement::Mismatch(_)),
                    "{other}"
                );
            }
        }
    }
}
