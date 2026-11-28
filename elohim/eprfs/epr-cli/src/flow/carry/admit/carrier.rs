//! The carrier record: what the runner device's trusted carrier states about one carried run,
//! after the recipe exits, and how `admit-verdict` holds a granted verdict to it.
//!
//! **What it is and is not.** It is a statement by the runner device's trusted carrier, written to
//! the same flow log the recipe's user can append to. It binds a verdict to an exit the carrier
//! observed, a time the carrier observed it at, and the machinery that ran. It is NOT a boundary
//! against code that runs with the device user's rights: such code can append a record of this
//! shape too. That boundary is the recipe's envelope, not this command.
//!
//! **The producer contract (nothing writes it today).** After the recipe exits, the carrier appends
//! one `Cite` on the carry claim's Commitment through the landing module's one event builder, as
//! the carry claim and the grant `Cite` are written: classified `dev-landing:carried`,
//! `reason:carried`, `measure:dev-landing@1`, and these `env:` slots, each at most once:
//!
//! | slot | | |
//! |---|---|---|
//! | `grant` | optional | the grant Commitment's CID; absent for an ungranted carry |
//! | `project`, `closure`, `commit` | required | the gate, its closure key, the full commit id |
//! | `attestationId` | required | the attestation the verdict names (matched, never inferred: the commit is the record's own slot, since the attestation's signed body does not carry it) |
//! | `machinery` | required | `exec-root` or `candidate`: whose tree's gate machinery ran |
//! | `execRootCommit` | required for `exec-root` | the trusted tree's full commit id |
//! | `exitStatus` | required | the exit the carrier itself observed |
//! | `exitedAt` | required | RFC3339, when the carrier observed that exit, on its own clock |
//!
//! It crosses as kind `carried` under `dev-landing@1`, so a sibling reads it with the fold's
//! `via:<runner>`, beside the verdict it vouches for.

use chrono::{DateTime, Utc};
use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord, ReaVerb};

use super::{env_values, AdmitRequest, VerdictSource};
use crate::flow::carry::grant::one_slot;
use crate::flow::note::{MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::via_device;

pub(crate) const CARRIER_KIND: &str = "carried";
const LANDING_MEASURE: &str = "dev-landing@1";

/// Whose gate machinery ran a carried gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Machinery {
    /// The trusted execution root at this commit.
    ExecRoot(String),
    /// The candidate's own tree.
    Candidate,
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
    pub attestation_id: String,
    pub machinery: Machinery,
    pub exit_status: i32,
    pub exited_at: DateTime<Utc>,
}

/// Whether an event is a carrier record at all (its kind), before its slots are judged.
fn is_carrier_kind(event: &FlowEvent) -> bool {
    let slots = &event.classified_as;
    event.action == ReaVerb::Cite
        && one_slot(slots, MEASURE_SLOT_PREFIX).as_deref() == Some(LANDING_MEASURE)
        && one_slot(slots, REASON_SLOT_PREFIX).as_deref() == Some(CARRIER_KIND)
}

impl CarrierRecord {
    /// One carrier record, or `Err` naming the first slot that is missing, repeated or malformed.
    /// A record never lets one of two values stand.
    pub(crate) fn parse(event: &FlowEvent) -> Result<Self, String> {
        let once = |name: &str| match env_values(event, name).as_slice() {
            [one] if !one.is_empty() => Ok((*one).to_string()),
            [] => Err(format!("carrier record names its {name}")),
            _ => Err(format!("carrier record names one {name}")),
        };
        let grant = match env_values(event, "grant").as_slice() {
            [] => None,
            [one] => Some(
                one.parse::<Cid>()
                    .map_err(|_| "carrier record's grant is a content identifier".to_string())?,
            ),
            _ => return Err("carrier record names one grant".into()),
        };
        let machinery = match (
            once("machinery")?.as_str(),
            env_values(event, "execRootCommit").as_slice(),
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
            project: once("project")?,
            closure: once("closure")?,
            commit: once("commit")?,
            attestation_id: once("attestationId")?,
            machinery,
            exit_status: once("exitStatus")?
                .parse()
                .map_err(|_| "carrier record's exitStatus is an integer".to_string())?,
            exited_at: DateTime::parse_from_rfc3339(&once("exitedAt")?)
                .map_err(|_| "carrier record's exitedAt is RFC3339".to_string())?
                .with_timezone(&Utc),
        })
    }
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

/// Every carrier record from the verdict's device that names this commit and closure. One that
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
            || !names(event, "commit", request.commit)
            || !names(event, "closure", request.closure)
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
    Agrees(DateTime<Utc>),
    None,
    Mismatch(Vec<String>),
    CandidateMachinery,
    ExitNonzero(i32),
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
    if named
        .iter()
        .any(|record| record.machinery == Machinery::Candidate)
    {
        return Judgement::CandidateMachinery;
    }
    if let Some(record) = named.iter().find(|record| record.exit_status != 0) {
        return Judgement::ExitNonzero(record.exit_status);
    }
    let stated = |name: &str| match env_values(verdict, name).as_slice() {
        [one] => Some((*one).to_string()),
        _ => None,
    };
    let carry = stated("carry");
    let attestation = stated("attestationId");
    let mut closest: Option<Vec<String>> = None;
    let mut agreeing = Vec::new();
    for record in &named {
        let mut differs = Vec::new();
        if attestation.as_deref() != Some(record.attestation_id.as_str()) {
            differs.push("carrier record names the verdict's attestationId".to_string());
        }
        if carry
            .as_deref()
            .is_some_and(|carry| carry != record.carry.to_string())
        {
            differs.push("carrier record is on the verdict's carry claim".to_string());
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
        return Judgement::Mismatch(closest.unwrap_or_default());
    };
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
    Judgement::Agrees(first.exited_at)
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
