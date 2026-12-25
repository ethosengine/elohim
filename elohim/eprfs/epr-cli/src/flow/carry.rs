//! `epr flow intend --carry` / `--release-carry` — a device that takes one miss of a landing
//! intent says so with a bounded carry claim, may release it early, and every device reads both
//! acts from its own fold.
//!
//! Station F4-ask, slice 2 (plan `2026-10-29-native-dev-tooling-over-peers-plan.md` §8, the five
//! tests of §9). The first slice posts a landing intent's misses: the gate projects and closure
//! keys the lander holds no verdict for. This module is the claim a carrier makes on one of them.
//!
//! **Two records.** The promise is a native `Commitment{Produce, Active, satisfies:[intent],
//! valid_until, bound}` in this device's own flow store. What crosses is one `Cite` event on the
//! intent atom, built by the landing module's one event builder like every other `dev-landing@1`
//! event, whose env slots name the project, the closure key, the misses event, the commitment's
//! CID and the claim's own `valid_until` (unix seconds). The fold appends only events, so the
//! commitment stays on its carrier and siblings read the claim from the event.
//!
//! **Identity and bound.** A carry is identified by (carrier device, intent, project, closure). A
//! replay is the same claim: it appends nothing and never moves `valid_until`. A claim written
//! before the previous one lapsed is read as a replay too, so a carrier cannot extend its own
//! hold by writing again; renewal is a new claim made after the old one lapsed.
//!
//! **What a carry is not.** It never passes a gate (only a `gate-verdict@1` does), it never
//! fences the lander, and it reserves nothing. A lander that sees a live carry from a fresh
//! sibling waits at most until the earliest of the carry's own `valid_until`, the lander's own
//! stop-waiting time and a monotonic local deadline its caller supplies; when anything is in
//! doubt (an unparseable time, a clock skew, a silent device) the answer is to run here.
//!
//! **Settlement, by fold only, by the misses rule.** A carry stops being live when its carrier
//! appends a release naming its commitment, its `valid_until` passes, or when the miss it answers
//! is no longer open in `misses::open_misses`: a
//! `gate-verdict@1` for its project and closure (green or red) folded from this device or an
//! admitted one (for a measurement, only the result of a claim on that same miss), or its intent landed, withdrawn, dismissed or superseded by the device that
//! announced it. A carry is written only on an open miss.
//!
//! **Two devices that claim at once** each see only their own claim until the exchange carries
//! the other's, so both may run the gate. That is harmless: the verdicts are the same closure's.
//! After the exchange the claim with the lowest commitment CID keeps it and the other carrier
//! reads `AlreadyCarried`.

pub(crate) mod admit;
pub(crate) mod grant;
pub(crate) mod grant_end;
#[cfg(feature = "peer")]
pub(crate) mod halt;
#[cfg(feature = "peer")]
pub(crate) mod landing;
#[cfg(feature = "peer")]
pub(crate) mod landing_gates;
#[cfg(feature = "peer")]
pub(crate) mod landing_grant;
#[cfg(feature = "peer")]
pub(crate) mod landing_offer;
pub(super) mod proposal;
#[cfg(feature = "peer")]
pub(super) mod update;
pub(super) mod watcher;

use crate::flow::ledger_view::LocalFlowStore;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, SecondsFormat, Utc};
use cid::Cid;
use elohim_epr_rea::{
    AgentRef, Bound, Commitment, CommitmentState, FlowEvent, FlowRecord, FlowStore, ReaVerb,
    ResourceSpec,
};
use serde::Serialize;

use super::intend::{self, EventCommon, INTENT_TAG, LANDING_MEASURE, VIA_PREFIX};
use super::measures::{self, MeasureRef, Registry};
use super::misses;
use super::note::{
    named_identity, resolve_attribution, resolve_runner_attribution, NoteActor, ENV_SLOT_PREFIX,
    MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX,
};
use super::{head_commit_provenance, repository_agent, repository_scope, FlowError, FlowResult};

/// The `dev-landing@1` kind of the crossing carry event (its `reason:` slot).
pub(crate) const CARRY_KIND: &str = "carry";

/// A release crosses under the existing `carry` kind so devices that admit carry events already
/// fold it; `env:release=1` distinguishes the release shape from the claim shape.
pub(crate) const RELEASE_KIND: &str = CARRY_KIND;

/// Slot 0 of a carry event, as every landing event's slot 0 is `dev-landing:<kind>`.
const CARRY_TAG: &str = "dev-landing:carry";

/// Slot 0 of a carry release event (the existing crossing policy's carry kind).
const RELEASE_TAG: &str = CARRY_TAG;

/// Slot 0 of a declined claim's local Commitment. It never crosses (only the claim event does), and
/// it is not [`CARRY_TAG`], so no carrier record can name a declined claim as its carry.
const DECLINED_TAG: &str = "dev-landing:carry-declined";

/// Whether a device stands admitted on this device's roster, as the caller reads it.
pub type Admits<'a> = dyn Fn(&str) -> bool + 'a;

/// What the caller asked to claim, already split out of argv.
pub struct CarryRequest<'a> {
    /// The landing intent's atom CID (the resource of every `dev-landing@1` event about it).
    pub intent: &'a str,
    /// The gate project the miss names.
    pub project: &'a str,
    /// The closure key of that gate, lowercase hexadecimal.
    pub closure: &'a str,
    /// The CID of the `misses` event that posted this miss.
    pub miss: &'a str,
    /// How long the claim holds from now, seconds. Never zero.
    pub valid_for_s: u64,
    /// The landing change, when no record in this store names it for the intent.
    pub change: Option<&'a str>,
    /// The carrier's runtime envelope bound, when its caller can read one.
    pub bound: Option<Bound>,
    pub measures: Option<&'a Path>,
    pub actor: &'a NoteActor,
    /// This device's did (`None` when it stands on no roster) and the admission it reads.
    pub me: Option<&'a str>,
    pub admits: &'a dyn Fn(&str) -> bool,
    /// Repository-local evidence that the open miss's commit reached its integration ref.
    pub landing: &'a dyn Fn(&misses::OpenMiss) -> misses::Landing,
    /// `--grant`: the claim is this device's runner acting under a steward's carry grant.
    pub granted: Option<Granted<'a>>,
}

/// A claim made under a carry grant (`--grant G --exec-root X`). The claim is the runner's act
/// (ruling R4 of the C1 cut): no actor, the steward in the steward slot, `env:runner`, and the
/// grant and execution root named on the crossing event.
pub struct Granted<'a> {
    /// The grant Commitment's CID.
    pub grant: &'a str,
    /// The execution root's commit, 40 to 64 lowercase hexadecimal characters.
    pub exec_root: &'a str,
    /// This device's did, the runner the grant must name.
    pub runner: &'a str,
}

/// What this device asks to release. The commitment identifies the claim without repeating its
/// project or closure on the command line.
pub struct ReleaseRequest<'a> {
    pub commitment: &'a str,
    pub measures: Option<&'a Path>,
    pub actor: &'a NoteActor,
    pub me: Option<&'a str>,
    pub admits: &'a dyn Fn(&str) -> bool,
    pub landing: &'a dyn Fn(&misses::OpenMiss) -> misses::Landing,
    /// `--grant`: the release is the runner's act under the grant the claim was made under.
    pub grant: Option<RunnerGrant<'a>>,
}

/// A grant a runner names on an act that is not itself checked against the grant's bound: a
/// release of a claim made under it, or a declined claim (C1 cut, N2 and N3).
pub struct RunnerGrant<'a> {
    /// The grant Commitment's CID.
    pub grant: &'a str,
    /// This device's did.
    pub runner: &'a str,
}

/// The closed set of reasons a carrier declines a miss under a grant (ruling R3 of the C1 cut).
pub const DECLINE_REASONS: [&str; 13] = [
    "grant",
    "signer",
    "declined-by-grant",
    "expired",
    "unanswered",
    "ref",
    "key",
    "governance",
    "exec-root",
    "capacity",
    "yield",
    "stopped",
    "raced",
];

/// Whether `name` may name a household peer in a record. `household.mjs` holds the same rule.
pub(crate) fn is_peer_name(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The closed form of what a `capacity` decline may say was missing: the household's fixture file, one
/// named peer of it, the same one to the end (`household-changed`), a sight of the processes that
/// serve it (`household-unreadable`), or the use of it, which another session held (`mesh-held`) or
/// asked for (`mesh-wanted`).
fn is_missing_token(token: &str) -> bool {
    const WORDS: [&str; 5] = [
        "household-fixture",
        "household-changed",
        "household-unreadable",
        "mesh-held",
        "mesh-wanted",
    ];
    WORDS.contains(&token)
        || token
            .strip_prefix("household-peer-")
            .is_some_and(is_peer_name)
}

/// What a carrier declines: one posted miss, under one grant, for one closed reason.
pub struct DeclineRequest<'a> {
    pub intent: &'a str,
    pub project: &'a str,
    pub closure: &'a str,
    /// The CID of the `misses` event that posted this miss.
    pub miss: &'a str,
    pub reason: &'a str,
    /// `--missing`: what a `capacity` decline lacked, in the form [`is_missing_token`] accepts.
    pub missing: Option<&'a str>,
    pub grant: RunnerGrant<'a>,
    /// The landing change, when no record in this store names it for the intent.
    pub change: Option<&'a str>,
    pub measures: Option<&'a Path>,
    pub me: Option<&'a str>,
    pub admits: &'a dyn Fn(&str) -> bool,
}

/// The machine-facing result of one carry write (`--json` consumers read this).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CarryReceipt {
    pub intent: String,
    pub project: String,
    pub closure: String,
    pub miss: String,
    pub commitment: String,
    pub event: String,
    pub valid_until: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dseq: Option<u64>,
    pub store: String,
    /// `false` when this device already held a live claim on the same miss: a replay.
    pub appended: bool,
    /// The grant Commitment the claim was made under, when it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant: Option<String>,
    /// The reason of a declined claim: a refusal recorded under the grant, which never holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declined: Option<String>,
    /// What a `capacity` decline said was missing on the carrier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
}

impl CarryReceipt {
    pub fn render(&self) {
        println!(
            "intend  carry     {}  {}={}  until {}{}",
            short(&self.intent),
            self.project,
            short(&self.closure),
            self.valid_until,
            if self.appended { "" } else { "  (replay)" }
        );
        if let Some(reason) = &self.declined {
            println!("        declined: {reason}");
        }
        if let Some(missing) = &self.missing {
            println!("        missing: {missing}");
        }
        println!("        commitment: {}", short(&self.commitment));
        println!("        event: {}", short(&self.event));
    }
}

/// The machine-facing result of one early release.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseReceipt {
    pub intent: String,
    pub commitment: String,
    pub event: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dseq: Option<u64>,
    pub store: String,
}

impl ReleaseReceipt {
    pub fn render(&self) {
        println!(
            "intend  release-carry  {}  ({})",
            short(&self.commitment),
            short(&self.intent)
        );
        println!("        event: {}", short(&self.event));
    }
}

/// One carry that holds now: not lapsed by its own `valid_until`, not settled by the fold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCarry {
    pub intent: String,
    pub project: String,
    pub closure: String,
    /// The carrier's did, or `None` for this device.
    pub carrier: Option<String>,
    /// The crossing carry event's CID.
    pub event: String,
    pub commitment: String,
    pub miss: String,
    /// Unix seconds, the carrier's own clock.
    pub valid_until: u64,
    /// When the carrier wrote it, unix milliseconds on its own clock.
    pub at_ms: Option<u64>,
}

/// Which question the decision answers.
pub enum CarryRole<'a> {
    /// A device that would take the miss: run it, or another device already carries it.
    Carrier,
    /// The device whose landing has the miss: run it here, or wait a bounded time for a carry.
    Lander(LanderBounds<'a>),
}

/// The bounds a lander's wait is held to. Every value is the caller's own reading.
pub struct LanderBounds<'a> {
    /// How young a carrier's last folded head must be to count it as present, from policy.
    /// `None` when it could not be read: the lander runs here.
    pub freshness_s: Option<u64>,
    /// The clock budget between devices, from policy. `None` when it could not be read.
    pub max_skew_s: Option<u64>,
    /// When this device last folded a head from a device, unix milliseconds on this clock.
    pub last_seen_ms: &'a dyn Fn(&str) -> Option<u64>,
    /// The lander's own stop-waiting time from its misses event, unix seconds.
    pub wait_until: Option<u64>,
    /// What remains of the lander's monotonic local deadline, seconds. A wall-clock jump never
    /// moves it, so it caps every wait this decision returns.
    pub max_wait_s: u64,
}

/// One decision request over the records of this device's fold.
pub struct CarryQuery<'a> {
    pub intent: &'a Cid,
    pub project: &'a str,
    pub closure: &'a str,
    pub admits: &'a dyn Fn(&str) -> bool,
    pub me: Option<&'a str>,
    pub now_unix_s: u64,
    pub role: CarryRole<'a>,
    /// Repository-local evidence that the open miss's commit reached its integration ref.
    pub landing: &'a dyn Fn(&misses::OpenMiss) -> misses::Landing,
}

/// The answer to "should this device run the gate for this miss?"
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", rename_all = "kebab-case")]
pub enum CarryDecision {
    /// Carrier role: no other admitted device holds a live carry that keeps the miss.
    Run,
    /// Carrier role: another admitted device's live carry keeps the miss.
    #[serde(rename_all = "camelCase")]
    AlreadyCarried {
        by: String,
        until: u64,
        commitment: String,
    },
    /// Carrier role: the miss no longer needs a carry because its landing or wait bound settled it.
    #[serde(rename_all = "camelCase")]
    Settled {
        by: misses::SettledBy,
        reason: String,
    },
    /// Lander role: no carry is worth waiting for; run the gate here (`NotCarried`).
    /// Wire: `{"decision":"run-here","reason":"…"}`.
    #[serde(rename_all = "camelCase")]
    RunHere { reason: String },
    /// Lander role: a fresh sibling carries the miss; wait at most `wait_s`, then run here.
    /// Wire: `{"decision":"wait","until":<unix s>,"by":"<did>","reason":"…"}`; `wait_s` and the
    /// keeping commitment are for this process only.
    #[serde(rename_all = "camelCase")]
    Wait {
        until: u64,
        by: String,
        reason: String,
        #[serde(skip)]
        wait_s: u64,
        #[serde(skip)]
        commitment: String,
    },
}

impl CarryDecision {
    pub fn render(&self) {
        match self {
            Self::Run => println!("carry   run"),
            Self::AlreadyCarried {
                by,
                until,
                commitment,
            } => println!(
                "carry   already carried by {}  until {until}  ({})",
                short(by),
                short(commitment)
            ),
            Self::Settled { reason, .. } => {
                println!("carry   settled: {reason}; nothing to run")
            }
            Self::RunHere { reason } => println!("carry   not carried: run here ({reason})"),
            Self::Wait {
                by, until, wait_s, ..
            } => println!(
                "carry   carried by {}: wait at most {wait_s} s (until {until}), then run here",
                short(by)
            ),
        }
    }
}

/// Write one carry claim on a miss: the native commitment and its crossing `Cite` event.
///
/// A live claim of this device's on the same (intent, project, closure) is returned unchanged,
/// with `appended: false`, whatever `valid_for_s` asks. A live claim of another admitted device
/// that keeps the miss refuses, naming it, before anything is appended.
///
/// # Errors
///
/// [`FlowError::InvalidArguments`] for a malformed request or an incumbent carrier;
/// [`FlowError::Unavailable`] when this root is not the store `epr peer serve` projects; store and
/// measure-registry errors as `epr flow intend` reports them.
/// The longest a single carry may claim a miss. The costliest gate measured on a device is the
/// storage gate at 3,535 s; two hours covers it from a cold slot and no more.
pub const MAX_VALID_FOR_S: u64 = 7_200;

pub fn write_carry(root: &Path, request: &CarryRequest<'_>) -> FlowResult<CarryReceipt> {
    intend::served_store_guard(root)?;
    let intent = parse_cid(request.intent, "--carry")?;
    let miss = parse_cid(request.miss, "--miss")?;
    validate_project(request.project)?;
    validate_closure(request.closure)?;
    if request.valid_for_s == 0 {
        return Err(FlowError::InvalidArguments(
            "--valid-for needs a positive number of seconds: a carry is bounded".to_string(),
        ));
    }
    if request.valid_for_s > MAX_VALID_FOR_S {
        return Err(FlowError::InvalidArguments(format!(
            "--valid-for is at most {MAX_VALID_FOR_S} seconds: a longer claim would hold other \
             carriers off a miss past any gate's measured cost; claim again when it lapses"
        )));
    }
    if let Some(change) = request.change {
        validate_one_line(change, "--change")?;
    }
    // A granted claim is refused before anything is read from the store when its grant does not
    // hold for this device and project now.
    let bound = match &request.granted {
        Some(granted) => {
            validate_exec_root(granted.exec_root)?;
            let bound = grant::acting_bound(root, granted.grant, granted.runner)?;
            bound.require_project(request.project)?;
            Some(bound)
        }
        None => None,
    };

    let registry_path = request
        .measures
        .map(Path::to_path_buf)
        .unwrap_or_else(|| measures::default_measures(root));
    let measure = MeasureRef::parse(LANDING_MEASURE, &registry_path)?;
    let registry = Registry::open(&registry_path)?;
    if !registry.declares(&measure) {
        return Err(FlowError::InvalidArguments(format!(
            "unknown measure `{LANDING_MEASURE}` — declare it in {} before writing a carry",
            registry_path.display()
        )));
    }
    let unit_slot = registry.declared_unit(&measure);
    let named = named_identity(request.actor.as_ref.as_deref())?;
    let (author, occurred_at) = head_commit_provenance(root).unwrap_or_else(|| {
        (
            repository_agent(root).map_or_else(|_| "unknown".to_string(), |agent| agent.0),
            Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        )
    });
    let (attribution, provider) = match &request.granted {
        Some(granted) => runner_attribution(root, granted.runner, &author),
        None => {
            let attribution =
                resolve_attribution(root, named, request.actor.session.as_deref(), &author);
            let provider = attribution.provider(&author);
            (attribution, provider)
        }
    };
    let receiver = repository_agent(root)?;
    let scope = repository_scope(root)?;

    let mut store = LocalFlowStore::open(root)?.transaction()?;
    let records = store.records()?;
    let now_ms = unix_ms();
    let now_s = now_ms / 1000;

    let open = require_open_miss(&records, request, &intent, &miss, now_s)?;
    if let Some(bound) = &bound {
        bound.require_ref(&open.git_ref)?;
    }
    // A request that would outlive its grant is refused `expired` before any replay can answer it
    // (review N-B2): a claim already on the miss does not make an overlong request acceptable.
    let valid_until = now_s.checked_add(request.valid_for_s).ok_or_else(|| {
        FlowError::InvalidArguments("--valid-for overflows the clock".to_string())
    })?;
    if let Some(bound) = &bound {
        bound.require_until(valid_until)?;
    }

    // A replay first: this device's own live claim on the same miss is the answer, unchanged,
    // but only when it was made under the same grant, runner and execution root (review N-B1).
    let live = live_carries(&records, request.admits, request.me, now_s);
    if let Some(own) = live.iter().find(|carry| {
        carry.carrier.is_none()
            && carry.intent == intent.to_string()
            && carry.project == request.project
            && carry.closure == request.closure
    }) {
        let held = granted_terms(&records, &own.event);
        let asked = request
            .granted
            .as_ref()
            .map(|granted| (granted.grant, granted.runner, granted.exec_root));
        if held != asked {
            return Err(FlowError::InvalidArguments(format!(
                "grant-mismatch: this device's live claim {} on {}={} was made {}, not {}; it is not replayed",
                own.commitment,
                request.project,
                request.closure,
                describe_terms(held),
                describe_terms(asked)
            )));
        }
        // The held claim must itself end within the grant; a replay returns it with its own
        // deadline, never extended.
        if let Some(bound) = &bound {
            bound.require_until(own.valid_until)?;
        }
        return Ok(receipt_from_live(root, own, &records, false));
    }
    if let CarryDecision::AlreadyCarried {
        by,
        until,
        commitment,
    } = decide(
        &records,
        &CarryQuery {
            intent: &intent,
            project: request.project,
            closure: request.closure,
            admits: request.admits,
            me: request.me,
            now_unix_s: now_s,
            role: CarryRole::Carrier,
            landing: request.landing,
        },
    ) {
        return Err(FlowError::InvalidArguments(format!(
            "{}={} of intent {intent} is already carried by {by} until {until} (commitment {commitment}); a second carry would only run it twice",
            request.project, request.closure
        )));
    }
    let change = match request.change {
        Some(change) => change.to_string(),
        None => intent_change(&records, &intent).ok_or_else(|| {
            FlowError::InvalidArguments(format!(
                "no record in this store names the change of intent {intent}; fold its misses event first or pass --change"
            ))
        })?,
    };

    let commitment = Commitment {
        action: ReaVerb::Produce,
        provider: AgentRef(provider.clone()),
        receiver: receiver.clone(),
        resource_spec: ResourceSpec {
            quantity: None,
            classified_as: commitment_slots(&change, request, &miss, &attribution),
        },
        in_scope_of: scope,
        valid_from: Some(rfc3339(now_s)),
        valid_until: Some(rfc3339(valid_until)),
        state: CommitmentState::Active,
        satisfies: vec![intent],
        bound: request.bound.clone(),
    };
    let commitment = FlowRecord::Commitment(commitment);
    let commitment_cid = commitment.cid()?;

    let dseq = intend::next_dseq(&records);
    let at = intend::unix_seconds_millis();
    let mut env = BTreeMap::from([
        ("at".to_string(), at.clone()),
        ("change".to_string(), change),
        ("closure".to_string(), request.closure.to_string()),
        ("commitment".to_string(), commitment_cid.to_string()),
        ("dseq".to_string(), dseq.to_string()),
        ("miss".to_string(), miss.to_string()),
        ("project".to_string(), request.project.to_string()),
        ("valid_until".to_string(), valid_until.to_string()),
    ]);
    if let Some(granted) = &request.granted {
        env.extend([
            ("grant".to_string(), granted.grant.to_string()),
            ("runner".to_string(), granted.runner.to_string()),
            ("exec_root".to_string(), granted.exec_root.to_string()),
        ]);
    }
    let common = EventCommon {
        provider: &provider,
        receiver: &receiver,
        scope: &scope,
        occurred_at: &occurred_at,
        unit_slot: unit_slot.as_deref(),
        attribution: &attribution,
    };
    let event = intend::event_record(CARRY_KIND, ReaVerb::Cite, intent, vec![], env, &common);
    let event_cid = event.cid()?;

    append_carry_records(&mut store, &records, commitment_cid, commitment, event)?;
    Ok(CarryReceipt {
        intent: intent.to_string(),
        project: request.project.to_string(),
        closure: request.closure.to_string(),
        miss: miss.to_string(),
        commitment: commitment_cid.to_string(),
        event: event_cid.to_string(),
        valid_until,
        at: Some(at),
        dseq: Some(dseq),
        store: intend::store_name(root),
        appended: true,
        grant: request
            .granted
            .as_ref()
            .map(|granted| granted.grant.to_string()),
        declined: None,
        missing: None,
    })
}

/// The runner arm of attribution (ruling R4 of the C1 cut): no actor and no session, the device's
/// steward of record in the steward slot, and a provider that is that steward (else the runner),
/// never the commit author. Session variables and process ancestry are never consulted.
/// The grant, runner and execution root a claim's crossing event `event` names, all three or none.
/// A claim that names only some of them reads as named, so it never equals a request.
fn granted_terms<'r>(
    records: &'r [(Cid, FlowRecord)],
    event: &str,
) -> Option<(&'r str, &'r str, &'r str)> {
    let event = records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Event(found) if cid.to_string() == event => Some(found),
        _ => None,
    })?;
    let env = |key: &str| intend::slot(&event.classified_as, &format!("{ENV_SLOT_PREFIX}{key}="));
    match (env("grant"), env("runner"), env("exec_root")) {
        (None, None, None) => None,
        (grant, runner, exec_root) => Some((
            grant.unwrap_or("<none>"),
            runner.unwrap_or("<none>"),
            exec_root.unwrap_or("<none>"),
        )),
    }
}

fn describe_terms(terms: Option<(&str, &str, &str)>) -> String {
    terms.map_or_else(
        || "without a grant".to_string(),
        |(grant, runner, exec_root)| {
            format!("under grant {grant} by runner {runner} at exec root {exec_root}")
        },
    )
}

fn runner_attribution(
    root: &Path,
    runner: &str,
    author: &str,
) -> (super::note::Attribution, String) {
    let attribution = resolve_runner_attribution(root, runner, author);
    let provider = attribution
        .steward
        .clone()
        .unwrap_or_else(|| runner.to_string());
    (attribution, provider)
}

fn append_carry_records(
    store: &mut impl FlowStore,
    records: &[(Cid, FlowRecord)],
    commitment_cid: Cid,
    commitment: FlowRecord,
    event: FlowRecord,
) -> FlowResult<()> {
    let mut batch = Vec::with_capacity(2);
    if !records.iter().any(|(cid, _)| *cid == commitment_cid) {
        batch.push(commitment);
    }
    batch.push(event);
    store.append_batch(batch)?;
    Ok(())
}

/// Append a declined claim: the carrier's refusal of one miss under one grant, recorded in the
/// claim's own shape so every device folds it (C1 cut, N2; ruling R3).
///
/// The claim's `valid_until` is its own time, so a reader that does not know `env:declined`
/// sees a claim that lapsed as it was written, and this reader never counts it as live or, by
/// ruling R1, as a carry. A live claim this device holds on the same miss is released in the same
/// batch. Grant checks are not applied, since a decline records a refusal; the grant must only
/// parse. A decline is one gate's: a second decline of the same miss event, project, closure and
/// grant appends nothing and returns the first, with `appended: false`. One misses event posts
/// every project of its intent, so another project of the same event is its own decline.
///
/// The native Commitment beside it is `Revoked` and is tagged `dev-landing:carry-declined`, so it
/// is never read as a carry claim a carrier record could name.
///
/// # Errors
///
/// [`FlowError::InvalidArguments`] for a malformed request, a reason outside
/// [`DECLINE_REASONS`], or a miss event that does not post this miss on this intent; store and
/// registry errors as `epr flow intend` reports them.
pub fn write_decline(root: &Path, request: &DeclineRequest<'_>) -> FlowResult<CarryReceipt> {
    intend::served_store_guard(root)?;
    let intent = parse_cid(request.intent, "--carry")?;
    let miss = parse_cid(request.miss, "--miss")?;
    validate_project(request.project)?;
    validate_closure(request.closure)?;
    parse_cid(request.grant.grant, "--grant")?;
    if !DECLINE_REASONS.contains(&request.reason) {
        return Err(FlowError::InvalidArguments(format!(
            "--declined needs one of {}, got `{}`",
            DECLINE_REASONS.join(" "),
            request.reason
        )));
    }
    if let Some(missing) = request.missing {
        if request.reason != "capacity" || !is_missing_token(missing) {
            return Err(FlowError::InvalidArguments(format!(
                "missing-token: --missing applies to `--declined capacity` and is household-fixture, household-changed, household-unreadable, household-peer-<name>, mesh-held or mesh-wanted, got `{missing}` with `{}`",
                request.reason
            )));
        }
    }
    if let Some(change) = request.change {
        validate_one_line(change, "--change")?;
    }
    let registry_path = request
        .measures
        .map(Path::to_path_buf)
        .unwrap_or_else(|| measures::default_measures(root));
    let measure = MeasureRef::parse(LANDING_MEASURE, &registry_path)?;
    let registry = Registry::open(&registry_path)?;
    if !registry.declares(&measure) {
        return Err(FlowError::InvalidArguments(format!(
            "unknown measure `{LANDING_MEASURE}` — declare it in {} before writing a carry",
            registry_path.display()
        )));
    }
    let unit_slot = registry.declared_unit(&measure);
    let (author, occurred_at) = head_commit_provenance(root).unwrap_or_else(|| {
        (
            repository_agent(root).map_or_else(|_| "unknown".to_string(), |agent| agent.0),
            Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        )
    });
    let (attribution, provider) = runner_attribution(root, request.grant.runner, &author);
    let receiver = repository_agent(root)?;
    let scope = repository_scope(root)?;

    let mut store = LocalFlowStore::open(root)?.transaction()?;
    let records = store.records()?;
    if let Some(first) = records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Event(event) => claim_from_event(*cid, event, request.admits, request.me)
            .filter(|claim| {
                claim.carrier.is_none()
                    && claim.declined.is_some()
                    && claim.miss == request.miss
                    && claim.project == request.project
                    && claim.closure == request.closure
                    && claim.grant.as_deref() == Some(request.grant.grant)
            })
            .map(|claim| (claim, event)),
        _ => None,
    }) {
        let (claim, event) = first;
        let env =
            |key: &str| intend::slot(&event.classified_as, &format!("{ENV_SLOT_PREFIX}{key}="));
        return Ok(CarryReceipt {
            intent: claim.intent.to_string(),
            project: claim.project,
            closure: claim.closure,
            miss: claim.miss,
            commitment: claim.commitment.to_string(),
            event: claim.event.to_string(),
            valid_until: claim.valid_until,
            at: env("at").map(str::to_string),
            dseq: claim.dseq,
            store: intend::store_name(root),
            appended: false,
            grant: claim.grant,
            declined: claim.declined,
            missing: env("missing").map(str::to_string),
        });
    }
    let posting = records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Event(event) if *cid == miss => Some(event),
        _ => None,
    });
    let posts_miss = posting.is_some_and(|event| {
        event.resource == intent
            && event.classified_as.first().map(String::as_str) == Some("dev-landing:misses")
            && intend::slot(&event.classified_as, &format!("{ENV_SLOT_PREFIX}miss="))
                .and_then(|raw| intend::posted_closures(raw).ok())
                .is_some_and(|posted| {
                    posted.get(request.project).map(String::as_str) == Some(request.closure)
                })
    });
    if !posts_miss {
        return Err(FlowError::InvalidArguments(format!(
            "event {miss} in this device's fold does not post the miss {}={} on intent {intent}",
            request.project, request.closure
        )));
    }
    let change = match request.change {
        Some(change) => change.to_string(),
        None => intent_change(&records, &intent).ok_or_else(|| {
            FlowError::InvalidArguments(format!(
                "no record in this store names the change of intent {intent}; pass --change"
            ))
        })?,
    };

    let now_s = unix_ms() / 1000;
    let common = EventCommon {
        provider: &provider,
        receiver: &receiver,
        scope: &scope,
        occurred_at: &occurred_at,
        unit_slot: unit_slot.as_deref(),
        attribution: &attribution,
    };
    let mut dseq = intend::next_dseq(&records);
    let at = intend::unix_seconds_millis();
    let mut batch = Vec::with_capacity(3);
    // This device's live claim on the miss ends in the same batch, before the decline. Only a claim
    // made under this same grant: a decline under another grant, or of a claim made without one,
    // does not release it and is refused (review N-B4).
    if let Some(held) = live_carries(&records, request.admits, request.me, now_s)
        .iter()
        .find(|carry| {
            carry.carrier.is_none()
                && carry.intent == intent.to_string()
                && carry.project == request.project
                && carry.closure == request.closure
        })
    {
        let held_grant = granted_terms(&records, &held.event).map(|(grant, _, _)| grant);
        if held_grant != Some(request.grant.grant) {
            return Err(FlowError::InvalidArguments(format!(
                "grant-mismatch: this device's live claim {} on this miss was made {}; a decline under grant {} does not release it",
                held.commitment,
                held_grant.map_or_else(|| "without a grant".to_string(), |grant| format!("under grant {grant}")),
                request.grant.grant
            )));
        }
        batch.push(release_record(
            &records,
            held,
            intent,
            dseq,
            &at,
            Some(&request.grant),
            &common,
        ));
        dseq += 1;
    }
    let mut slots = vec![
        DECLINED_TAG.to_string(),
        change.clone(),
        format!("project:{}", request.project),
        format!("closure:{}={}", request.project, request.closure),
        format!("miss:{miss}"),
        format!("grant:{}", request.grant.grant),
        format!("declined:{}", request.reason),
    ];
    attribution.append_slots(&mut slots);
    let commitment = FlowRecord::Commitment(Commitment {
        action: ReaVerb::Produce,
        provider: AgentRef(provider.clone()),
        receiver: receiver.clone(),
        resource_spec: ResourceSpec {
            quantity: None,
            classified_as: slots,
        },
        in_scope_of: scope,
        valid_from: Some(rfc3339(now_s)),
        valid_until: Some(rfc3339(now_s)),
        state: CommitmentState::Revoked,
        satisfies: vec![intent],
        bound: None,
    });
    let commitment_cid = commitment.cid()?;
    let mut env = BTreeMap::from([
        ("at".to_string(), at.clone()),
        ("change".to_string(), change),
        ("closure".to_string(), request.closure.to_string()),
        ("commitment".to_string(), commitment_cid.to_string()),
        ("declined".to_string(), request.reason.to_string()),
        ("dseq".to_string(), dseq.to_string()),
        ("grant".to_string(), request.grant.grant.to_string()),
        ("miss".to_string(), miss.to_string()),
        ("project".to_string(), request.project.to_string()),
        ("runner".to_string(), request.grant.runner.to_string()),
        ("valid_until".to_string(), now_s.to_string()),
    ]);
    if let Some(missing) = request.missing {
        env.insert("missing".to_string(), missing.to_string());
    }
    let event = intend::event_record(CARRY_KIND, ReaVerb::Cite, intent, vec![], env, &common);
    let event_cid = event.cid()?;
    if !records.iter().any(|(cid, _)| *cid == commitment_cid) {
        batch.push(commitment);
    }
    batch.push(event);
    store.append_batch(batch)?;
    Ok(CarryReceipt {
        intent: intent.to_string(),
        project: request.project.to_string(),
        closure: request.closure.to_string(),
        miss: miss.to_string(),
        commitment: commitment_cid.to_string(),
        event: event_cid.to_string(),
        valid_until: now_s,
        at: Some(at),
        dseq: Some(dseq),
        store: intend::store_name(root),
        appended: true,
        grant: Some(request.grant.grant.to_string()),
        declined: Some(request.reason.to_string()),
        missing: request.missing.map(str::to_string),
    })
}

/// Append this device's early release of one live carry. A release is an event on the intent atom
/// and names the commitment it ends; no mutable commitment state is introduced.
///
/// # Errors
///
/// [`FlowError::InvalidArguments`] when the commitment is not this device's live claim (including
/// a sibling's, a lapsed/settled claim, or one already released); store and registry errors as
/// `epr flow intend` reports them.
pub fn write_release(root: &Path, request: &ReleaseRequest<'_>) -> FlowResult<ReleaseReceipt> {
    intend::served_store_guard(root)?;
    let commitment = parse_cid(request.commitment, "--release-carry")?;
    if let Some(granted) = &request.grant {
        parse_cid(granted.grant, "--grant")?;
    }
    let registry_path = request
        .measures
        .map(Path::to_path_buf)
        .unwrap_or_else(|| measures::default_measures(root));
    let measure = MeasureRef::parse(LANDING_MEASURE, &registry_path)?;
    let registry = Registry::open(&registry_path)?;
    if !registry.declares(&measure) {
        return Err(FlowError::InvalidArguments(format!(
            "unknown measure `{LANDING_MEASURE}` — declare it in {} before releasing a carry",
            registry_path.display()
        )));
    }
    let unit_slot = registry.declared_unit(&measure);
    let named = named_identity(request.actor.as_ref.as_deref())?;
    let (author, occurred_at) = head_commit_provenance(root).unwrap_or_else(|| {
        (
            repository_agent(root).map_or_else(|_| "unknown".to_string(), |agent| agent.0),
            Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        )
    });
    let (attribution, provider) = match &request.grant {
        Some(granted) => runner_attribution(root, granted.runner, &author),
        None => {
            let attribution =
                resolve_attribution(root, named, request.actor.session.as_deref(), &author);
            let provider = attribution.provider(&author);
            (attribution, provider)
        }
    };
    let receiver = repository_agent(root)?;
    let scope = repository_scope(root)?;

    let mut store = LocalFlowStore::open(root)?.transaction()?;
    let records = store.records()?;
    let claims: Vec<Claim> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Event(event) => claim_from_event(*cid, event, request.admits, request.me),
            _ => None,
        })
        .filter(|claim| claim.commitment == commitment)
        .collect();
    if claims.iter().all(|claim| claim.carrier.is_some()) {
        let owner = claims
            .first()
            .and_then(|claim| claim.carrier.as_deref())
            .unwrap_or("no device in this fold");
        return Err(FlowError::InvalidArguments(format!(
            "carry commitment {commitment} was not made by this device (owner: {owner})"
        )));
    }
    let now_s = unix_ms() / 1000;
    let live = live_carries(&records, request.admits, request.me, now_s);
    let Some(claim) = live
        .iter()
        .find(|claim| claim.carrier.is_none() && claim.commitment == commitment.to_string())
    else {
        return Err(FlowError::InvalidArguments(format!(
            "carry commitment {commitment} is already released, settled, or lapsed"
        )));
    };
    // A granted claim is released only with its own grant, and an ungranted one only without
    // a grant (review N-B4).
    let claimed = claims
        .iter()
        .find(|candidate| candidate.event.to_string() == claim.event)
        .and_then(|candidate| candidate.grant.as_deref());
    let named = request.grant.as_ref().map(|granted| granted.grant);
    if claimed != named {
        return Err(FlowError::InvalidArguments(format!(
            "grant-mismatch: carry commitment {commitment} was claimed under {}, not {}",
            claimed.map_or_else(|| "no grant".to_string(), |grant| format!("grant {grant}")),
            named.map_or_else(
                || "without a grant".to_string(),
                |grant| format!("grant {grant}")
            )
        )));
    }
    // The local landing probe is part of the same liveness reading as a carry decision. Calling it
    // here makes a release refuse if the miss settled between the live fold above and this append.
    if let CarryDecision::Settled { reason, .. } = decide(
        &records,
        &CarryQuery {
            intent: &claim.intent.parse().map_err(|_| {
                FlowError::InvalidArguments("the carry's intent is not a content identifier".into())
            })?,
            project: &claim.project,
            closure: &claim.closure,
            admits: request.admits,
            me: request.me,
            now_unix_s: now_s,
            role: CarryRole::Carrier,
            landing: request.landing,
        },
    ) {
        return Err(FlowError::InvalidArguments(reason));
    }

    let intent: Cid = claim.intent.parse().map_err(|_| {
        FlowError::InvalidArguments("the carry's intent is not a content identifier".into())
    })?;
    let dseq = intend::next_dseq(&records);
    let at = intend::unix_seconds_millis();
    let common = EventCommon {
        provider: &provider,
        receiver: &receiver,
        scope: &scope,
        occurred_at: &occurred_at,
        unit_slot: unit_slot.as_deref(),
        attribution: &attribution,
    };
    let event = release_record(
        &records,
        claim,
        intent,
        dseq,
        &at,
        request.grant.as_ref(),
        &common,
    );
    let event_cid = event.cid()?;
    store.append(event)?;
    Ok(ReleaseReceipt {
        intent: intent.to_string(),
        commitment: commitment.to_string(),
        event: event_cid.to_string(),
        at: Some(at),
        dseq: Some(dseq),
        store: intend::store_name(root),
    })
}

/// The crossing release of this device's live claim `claim`, numbered `dseq`.
fn release_record(
    records: &[(Cid, FlowRecord)],
    claim: &LiveCarry,
    intent: Cid,
    dseq: u64,
    at: &str,
    grant: Option<&RunnerGrant<'_>>,
    common: &EventCommon<'_>,
) -> FlowRecord {
    let change = intent_change(records, &intent).unwrap_or_default();
    let mut env = BTreeMap::from([
        ("at".to_string(), at.to_string()),
        ("change".to_string(), change),
        ("closure".to_string(), claim.closure.clone()),
        ("commitment".to_string(), claim.commitment.clone()),
        ("dseq".to_string(), dseq.to_string()),
        ("project".to_string(), claim.project.clone()),
        ("release".to_string(), "1".to_string()),
    ]);
    if let Some(granted) = grant {
        env.extend([
            ("grant".to_string(), granted.grant.to_string()),
            ("runner".to_string(), granted.runner.to_string()),
        ]);
    }
    intend::event_record(RELEASE_KIND, ReaVerb::Cite, intent, vec![], env, common)
}

/// The records of the flow store at `root`, or none when it has no store yet.
///
/// # Errors
///
/// The store's own read errors.
pub fn fold_records(root: &Path) -> FlowResult<Vec<(Cid, FlowRecord)>> {
    if crate::flow::plane::flows_present(root) {
        Ok(LocalFlowStore::open(root)?.records()?)
    } else {
        Ok(Vec::new())
    }
}

/// Every carry that holds at `now_unix_s` in this device's fold, one per (carrier, intent,
/// project, closure), in a stable order.
///
/// A carry counts only from this device (no `via:` slot) or from a device `admits` admits; a
/// record folded back from this device itself (`via:` = `me`) is not counted twice. A claim
/// written while the same carrier's previous claim on the same miss still held is a replay and
/// never extends it. A lapsed carry, or one settled by the fold (see the module documentation),
/// is excluded.
#[must_use]
pub fn live_carries(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    now_unix_s: u64,
) -> Vec<LiveCarry> {
    let releases: Vec<Release> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Event(event) => release_from_event(*cid, event, admits, me),
            _ => None,
        })
        .collect();
    let mut chains: BTreeMap<(Option<String>, String, String, String), Vec<Claim>> =
        BTreeMap::new();
    for (cid, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        // A declined claim records a refusal; it never holds a miss, whatever the clocks say.
        let Some(claim) =
            claim_from_event(*cid, event, admits, me).filter(|claim| claim.declined.is_none())
        else {
            continue;
        };
        chains
            .entry((
                claim.carrier.clone(),
                claim.intent.to_string(),
                claim.project.clone(),
                claim.closure.clone(),
            ))
            .or_default()
            .push(claim);
    }
    let mut live = Vec::new();
    for (_, mut claims) in chains {
        // The carrier's own order: its record counter, which a clock step cannot reorder.
        claims.sort_by(|left, right| {
            (left.dseq, left.at_ms, left.event.to_bytes()).cmp(&(
                right.dseq,
                right.at_ms,
                right.event.to_bytes(),
            ))
        });
        let mut current: Option<Claim> = None;
        for claim in claims {
            let renews = match &current {
                None => true,
                Some(held) => {
                    claim.at_ms.is_some_and(|at| at / 1000 >= held.valid_until)
                        || releases.iter().any(|release| {
                            release_matches_claim(release, held)
                                && release_order(release) < claim_order(&claim)
                        })
                }
            };
            if renews {
                current = Some(claim);
            }
        }
        let Some(claim) = current else {
            continue;
        };
        if now_unix_s >= claim.valid_until
            || releases
                .iter()
                .any(|release| release_matches_claim(release, &claim))
            || miss_settled(
                records,
                admits,
                me,
                &claim.intent.to_string(),
                &claim.project,
                &claim.closure,
            )
        {
            continue;
        }
        live.push(LiveCarry {
            intent: claim.intent.to_string(),
            project: claim.project,
            closure: claim.closure,
            carrier: claim.carrier,
            event: claim.event.to_string(),
            commitment: claim.commitment.to_string(),
            miss: claim.miss,
            valid_until: claim.valid_until,
            at_ms: claim.at_ms,
        });
    }
    live
}

/// Answer one carrier's or one lander's question about one miss, from this device's fold.
#[must_use]
pub fn decide(records: &[(Cid, FlowRecord)], query: &CarryQuery<'_>) -> CarryDecision {
    let intent = query.intent.to_string();
    if let Some(miss) = matching_open_miss(
        records,
        query.admits,
        query.me,
        &intent,
        query.project,
        query.closure,
    ) {
        let (_, mut settled) =
            misses::offerable_misses(vec![miss], query.landing, query.now_unix_s);
        if let Some(settled) = settled.pop() {
            let reason = settled_reason(&settled.miss, settled.by);
            return match &query.role {
                CarryRole::Carrier => CarryDecision::Settled {
                    by: settled.by,
                    reason,
                },
                CarryRole::Lander(_) => CarryDecision::RunHere { reason },
            };
        }
    }
    let matching: Vec<LiveCarry> = live_carries(records, query.admits, query.me, query.now_unix_s)
        .into_iter()
        .filter(|carry| {
            carry.intent == intent
                && carry.project == query.project
                && carry.closure == query.closure
        })
        .collect();
    match &query.role {
        CarryRole::Carrier => carrier_decision(&matching),
        CarryRole::Lander(bounds) => lander_decision(&matching, bounds, query.now_unix_s),
    }
}

fn carrier_decision(matching: &[LiveCarry]) -> CarryDecision {
    let Some(keeper) = lowest_commitment(matching.iter().filter(|c| c.carrier.is_some())) else {
        return CarryDecision::Run;
    };
    let own = lowest_commitment(matching.iter().filter(|c| c.carrier.is_none()));
    if own.is_some_and(|own| commitment_key(own) < commitment_key(keeper)) {
        return CarryDecision::Run;
    }
    CarryDecision::AlreadyCarried {
        by: keeper.carrier.clone().unwrap_or_default(),
        until: keeper.valid_until,
        commitment: keeper.commitment.clone(),
    }
}

fn lander_decision(
    matching: &[LiveCarry],
    bounds: &LanderBounds<'_>,
    now_unix_s: u64,
) -> CarryDecision {
    let run_here = |reason: &str| CarryDecision::RunHere {
        reason: reason.to_string(),
    };
    let siblings: Vec<&LiveCarry> = matching.iter().filter(|c| c.carrier.is_some()).collect();
    if siblings.is_empty() {
        return run_here("no admitted device carries this miss");
    }
    let (Some(freshness_s), Some(max_skew_s)) = (bounds.freshness_s, bounds.max_skew_s) else {
        return run_here(
            "berth.channel.freshness_s or max_skew_s is unreadable from the pool policy; no guess is made",
        );
    };
    if bounds.wait_until.is_some_and(|until| until <= now_unix_s) {
        return run_here("this landing's own stop-waiting time has passed");
    }
    if bounds.max_wait_s == 0 {
        return run_here("this landing's local deadline has passed");
    }
    let now_ms = now_unix_s.saturating_mul(1000);
    let fresh = siblings.into_iter().filter(|carry| {
        let carrier = carry.carrier.as_deref().unwrap_or_default();
        // A head folded in this device's future means its clock stepped back: in doubt.
        let present = (bounds.last_seen_ms)(carrier)
            .is_some_and(|seen| seen <= now_ms && now_ms - seen < freshness_s.saturating_mul(1000));
        // A carry written further ahead of this clock than the skew budget is in doubt too.
        let sane = carry
            .at_ms
            .is_some_and(|at| at <= now_ms.saturating_add(max_skew_s.saturating_mul(1000)));
        present && sane
    });
    let Some(keeper) = lowest_commitment(fresh) else {
        return run_here("no carrier of this miss has a fresh head, or its clock is in doubt");
    };
    let mut until = keeper.valid_until;
    if let Some(own) = bounds.wait_until {
        until = until.min(own);
    }
    until = until.min(now_unix_s.saturating_add(bounds.max_wait_s));
    let wait_s = until.saturating_sub(now_unix_s);
    if wait_s == 0 {
        return run_here("the wait bound has passed");
    }
    let by = keeper.carrier.clone().unwrap_or_default();
    CarryDecision::Wait {
        reason: format!(
            "{by} carries this miss under commitment {}; waiting at most {wait_s} s, then running here",
            keeper.commitment
        ),
        by,
        until,
        wait_s,
        commitment: keeper.commitment.clone(),
    }
}

/// The deterministic tie-break both devices compute alike: the lowest commitment CID's bytes.
fn lowest_commitment<'a>(carries: impl Iterator<Item = &'a LiveCarry>) -> Option<&'a LiveCarry> {
    carries.min_by(|left, right| commitment_key(left).cmp(&commitment_key(right)))
}

fn commitment_key(carry: &LiveCarry) -> Vec<u8> {
    carry.commitment.parse::<Cid>().map_or_else(
        |_| carry.commitment.clone().into_bytes(),
        |cid| cid.to_bytes(),
    )
}

/// The open miss this carry answers: the one `open_misses` folds for (intent, project, closure),
/// and its posting event must be the misses event the carrier named.
fn require_open_miss(
    records: &[(Cid, FlowRecord)],
    request: &CarryRequest<'_>,
    intent: &Cid,
    miss: &Cid,
    now_s: u64,
) -> FlowResult<misses::OpenMiss> {
    let intent_text = intent.to_string();
    let Some(found) = matching_open_miss(
        records,
        request.admits,
        request.me,
        &intent_text,
        request.project,
        request.closure,
    ) else {
        return Err(FlowError::InvalidArguments(format!(
            "no open miss {}={} on intent {intent} in this device's fold: it was never posted here, or a verdict or the intent's settlement already closed it",
            request.project, request.closure
        )));
    };
    if found.event != miss.to_string() {
        return Err(FlowError::InvalidArguments(format!(
            "the open miss {}={} on intent {intent} was posted by event {}, not {miss}",
            request.project, request.closure, found.event
        )));
    }
    let (mut open, mut settled) = misses::offerable_misses(vec![found], request.landing, now_s);
    if let Some(settled) = settled.pop() {
        return Err(FlowError::InvalidArguments(settled_reason(
            &settled.miss,
            settled.by,
        )));
    }
    open.pop().ok_or_else(|| {
        FlowError::InvalidArguments(format!(
            "no open miss {}={} on intent {intent} in this device's fold",
            request.project, request.closure
        ))
    })
}

fn matching_open_miss(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    intent: &str,
    project: &str,
    closure: &str,
) -> Option<misses::OpenMiss> {
    misses::open_misses(records, admits, me)
        .into_iter()
        .find(|open| open.intent == intent && open.project == project && open.closure == closure)
}

fn settled_reason(miss: &misses::OpenMiss, by: misses::SettledBy) -> String {
    match by {
        misses::SettledBy::Landing => {
            "the miss is settled: its commit is on the fetched origin/dev or origin/main"
                .to_string()
        }
        misses::SettledBy::WaitUntil => format!(
            "the miss is settled: its wait-until {} has passed",
            miss.wait_until.unwrap_or_default()
        ),
    }
}

/// The lander's own stop-waiting time for one of its misses, as its misses event carries it.
#[must_use]
pub fn own_wait_until(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    intent: &Cid,
    project: &str,
    closure: &str,
) -> Option<u64> {
    let intent = intent.to_string();
    misses::open_misses(records, admits, me)
        .into_iter()
        .find(|open| {
            open.announcer.is_none()
                && open.intent == intent
                && open.project == project
                && open.closure == closure
        })?
        .wait_until
}

struct Claim {
    event: Cid,
    carrier: Option<String>,
    intent: Cid,
    project: String,
    closure: String,
    miss: String,
    commitment: Cid,
    valid_until: u64,
    at_ms: Option<u64>,
    dseq: Option<u64>,
    /// `env:grant`: the grant Commitment a granted claim was made under.
    grant: Option<String>,
    /// `env:declined`: the reason of a declined claim, which records a refusal and never holds.
    declined: Option<String>,
}

struct Release {
    event: Cid,
    carrier: Option<String>,
    intent: Cid,
    commitment: Cid,
    at_ms: Option<u64>,
    dseq: Option<u64>,
}

/// One crossing carry event read as a claim, or `None` when it is not one, names a field twice,
/// or comes from a device that is not admitted.
fn claim_from_event(
    cid: Cid,
    event: &FlowEvent,
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
) -> Option<Claim> {
    let slots = &event.classified_as;
    if slots.first().map(String::as_str) != Some(CARRY_TAG)
        || intend::slot(slots, MEASURE_SLOT_PREFIX) != Some(LANDING_MEASURE)
        || intend::slot(slots, REASON_SLOT_PREFIX) != Some(CARRY_KIND)
    {
        return None;
    }
    let carrier = match writer(event)? {
        Some(device) if Some(device) == me || !admits(device) => return None,
        other => other.map(str::to_string),
    };
    let env = |key: &str| intend::slot(slots, &format!("{ENV_SLOT_PREFIX}{key}="));
    Some(Claim {
        event: cid,
        carrier,
        intent: event.resource,
        project: env("project")?.to_string(),
        closure: env("closure")?.to_string(),
        miss: env("miss")?.to_string(),
        commitment: env("commitment")?.parse().ok()?,
        valid_until: env("valid_until")?.parse().ok()?,
        at_ms: env("at").and_then(intend::unix_slot_ms),
        dseq: env("dseq").and_then(|raw| raw.parse().ok()),
        grant: env("grant").map(str::to_string),
        declined: env("declined").map(str::to_string),
    })
}

/// Whether `carrier` (`None`: this device) ever claimed a carry, live or lapsed, of `project` at
/// `closure` whose miss event names `commit`. Read by `admit-verdict` so that a verdict whose own
/// recorder omits its grant is still judged as a carried one.
///
/// A declined claim is no carry (ruling R1 of the C1 cut): a device that declined a miss and later
/// ran the same gate for itself recorded an ordinary verdict. A stopped run keeps its original,
/// undeclined claim, so it still reads as carried.
pub(crate) fn carried_by(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    carrier: Option<&str>,
    project: &str,
    closure: &str,
    commit: &str,
) -> bool {
    records.iter().any(|(cid, record)| match record {
        FlowRecord::Event(event) => {
            claim_from_event(*cid, event, admits, me).is_some_and(|claim| {
                claim.declined.is_none()
                    && claim.carrier.as_deref() == carrier
                    && claim.project == project
                    && claim.closure == closure
                    && miss_event_commit(records, me, &claim.miss) == Some(commit)
            })
        }
        _ => false,
    })
}

/// An admitted sibling's declined claim on a posted miss: a reading for the requester, who
/// otherwise cannot tell a refused miss from an unseen one (ruling of 2026-12-06 on finding 2).
/// N4 stands for decisions: no carry decision, claim, hold or wait reads these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiblingDecline {
    /// The device that wrote the declined claim, as its claim names it.
    pub device: String,
    /// The decline itself, read as that device's claim says.
    pub decline: Decline,
}

/// Admitted siblings' declined claims on the miss that event `miss` posted for `project` at
/// `closure`, in the order they were written. This device's own and an unadmitted device's are
/// never listed: the admission is the one [`live_carries`] reads.
#[must_use]
pub fn sibling_declines(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    miss: &str,
    project: &str,
    closure: &str,
) -> Vec<SiblingDecline> {
    // A sibling names the miss by the id its folded copy has.
    let folded = me.and_then(|me| {
        records.iter().find_map(|(cid, record)| match record {
            FlowRecord::Event(event) if cid.to_string() == miss => misses::folded_id(event, me),
            _ => None,
        })
    });
    let mut declines: Vec<(Option<u64>, SiblingDecline)> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Event(event) => claim_from_event(*cid, event, admits, me),
            _ => None,
        })
        .filter(|claim| claim.miss == miss || Some(&claim.miss) == folded.as_ref())
        .filter(|claim| claim.project == project && claim.closure == closure)
        .filter_map(|claim| {
            Some((
                claim.dseq,
                SiblingDecline {
                    device: claim.carrier?,
                    decline: Decline {
                        grant: claim.grant?,
                        reason: claim.declined?,
                        at: claim.valid_until,
                    },
                },
            ))
        })
        .collect();
    declines
        .sort_by(|(a, x), (b, y)| (a, &x.device, x.decline.at).cmp(&(b, &y.device, y.decline.at)));
    declines.into_iter().map(|(_, decline)| decline).collect()
}

/// One of this device's declined claims on a posted miss (C1 cut, N4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decline {
    /// The grant Commitment the miss was declined under.
    pub grant: String,
    /// The reason, one of [`DECLINE_REASONS`].
    pub reason: String,
    /// When it was declined: the claim's own `valid_until`, unix seconds on this clock.
    pub at: u64,
}

/// This device's own declined claims on the miss that event `miss` posted for `project` at
/// `closure`, in the order they were written. A sibling's declines are its own business and are
/// not listed.
#[must_use]
pub fn own_declines(
    records: &[(Cid, FlowRecord)],
    miss: &str,
    project: &str,
    closure: &str,
) -> Vec<Decline> {
    let mut declines: Vec<(Option<u64>, Decline)> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Event(event) => claim_from_event(*cid, event, &|_| false, None),
            _ => None,
        })
        .filter(|claim| {
            claim.carrier.is_none()
                && claim.miss == miss
                && claim.project == project
                && claim.closure == closure
        })
        .filter_map(|claim| {
            Some((
                claim.dseq,
                Decline {
                    grant: claim.grant?,
                    reason: claim.declined?,
                    at: claim.valid_until,
                },
            ))
        })
        .collect();
    declines.sort_by_key(|(dseq, decline)| (*dseq, decline.at));
    declines.into_iter().map(|(_, decline)| decline).collect()
}

/// Recheck a local grant and the exact live claim before signing a carried result.
#[cfg(feature = "peer")]
pub(crate) fn check_publication(
    root: &Path,
    device: &str,
    grant: &str,
    carry: &str,
    project: &str,
    closure: &str,
    commit: &str,
) -> FlowResult<()> {
    let bound = grant::acting_bound(root, grant, device)?;
    let records = grant::read_records(root)?;
    let now = chrono::Utc::now().timestamp() as u64;
    let fold = DeviceFold::read(root);
    let live = live_carries(&records, &|did| fold.admits(did), fold.me.as_deref(), now);
    bound.require_project(project)?;
    for claim in live {
        if claim.carrier.is_some()
            || claim.commitment != carry
            || claim.project != project
            || claim.closure != closure
            || !matches!(granted_terms(&records,&claim.event), Some((g,runner,_)) if g == grant && runner == device)
        {
            continue;
        }
        let Some(open) = matching_open_miss(
            &records,
            &|did| fold.admits(did),
            fold.me.as_deref(),
            &claim.intent,
            project,
            closure,
        ) else {
            continue;
        };
        if open.event != claim.miss || open.commit != commit || open.announcer.is_none() {
            continue;
        }
        bound.require_ref(&open.git_ref)?;
        bound.require_until(claim.valid_until)?;
        let (offered, _) = misses::offerable_misses(vec![open], &misses::landing_probe(root), now);
        if !offered.is_empty() {
            return Ok(());
        }
    }
    Err(FlowError::InvalidArguments(
        "no matching live granted carry".into(),
    ))
}

/// The one commit named by the miss event `miss`, or `None` when the event is absent or its commit
/// slot is absent or ambiguous. A sibling's claim names this device's own miss by its folded id, so
/// `me` finds that one too. Carry readers and carrier writers share this resolution so a claim
/// cannot bind to one interpretation of its miss while admission reads another.
pub(crate) fn miss_event_commit<'a>(
    records: &'a [(Cid, FlowRecord)],
    me: Option<&str>,
    miss: &str,
) -> Option<&'a str> {
    let named = |cid: &Cid, event: &FlowEvent| {
        cid.to_string() == miss
            || (event.classified_as.first().map(String::as_str) == Some("dev-landing:misses")
                && me.and_then(|me| misses::folded_id(event, me)).as_deref() == Some(miss))
    };
    records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Event(event) if named(cid, event) => {
            let prefix = format!("{ENV_SLOT_PREFIX}commit=");
            let mut commits = event
                .classified_as
                .iter()
                .filter_map(|slot| slot.strip_prefix(&prefix));
            let commit = commits.next()?;
            commits.next().is_none().then_some(commit)
        }
        _ => None,
    })
}

/// One crossing release event, admitted under the same writer rule as its claim.
fn release_from_event(
    cid: Cid,
    event: &FlowEvent,
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
) -> Option<Release> {
    let slots = &event.classified_as;
    if slots.first().map(String::as_str) != Some(RELEASE_TAG)
        || intend::slot(slots, MEASURE_SLOT_PREFIX) != Some(LANDING_MEASURE)
        || intend::slot(slots, REASON_SLOT_PREFIX) != Some(RELEASE_KIND)
    {
        return None;
    }
    let carrier = match writer(event)? {
        Some(device) if Some(device) == me || !admits(device) => return None,
        other => other.map(str::to_string),
    };
    let env = |key: &str| intend::slot(slots, &format!("{ENV_SLOT_PREFIX}{key}="));
    if env("release") != Some("1") {
        return None;
    }
    Some(Release {
        event: cid,
        carrier,
        intent: event.resource,
        commitment: env("commitment")?.parse().ok()?,
        at_ms: env("at").and_then(intend::unix_slot_ms),
        dseq: env("dseq").and_then(|raw| raw.parse().ok()),
    })
}

fn release_matches_claim(release: &Release, claim: &Claim) -> bool {
    release.carrier == claim.carrier
        && release.intent == claim.intent
        && release.commitment == claim.commitment
        && release_order(release) > claim_order(claim)
}

fn claim_order(claim: &Claim) -> (Option<u64>, Option<u64>, Vec<u8>) {
    (claim.dseq, claim.at_ms, claim.event.to_bytes())
}

fn release_order(release: &Release) -> (Option<u64>, Option<u64>, Vec<u8>) {
    (release.dseq, release.at_ms, release.event.to_bytes())
}

/// The device that wrote a folded event (`Some(Some(did))`), this device (`Some(None)`), or
/// `None` when the event names more than one writer and so names none.
fn writer(event: &FlowEvent) -> Option<Option<&str>> {
    let mut vias = event
        .classified_as
        .iter()
        .filter_map(|value| value.strip_prefix(VIA_PREFIX));
    let first = vias.next();
    vias.next().is_none().then_some(first)
}

/// Whether the miss `(intent, project, closure)` is settled, by exactly the rule `open_misses`
/// folds, so a carry and a miss settle by one rule: a `gate-verdict@1` for that project and
/// closure (green or red) from this or an admitted device (for a measurement, only the result of a
/// claim on that same miss), or the intent landed, withdrawn, dismissed or superseded by its
/// announcer. A miss no event ever posted is settled too, since
/// there is nothing open to carry.
///
/// The rule has one home, `misses::miss_settled`, which also settles an older intent's misses
/// when its announcer posts newer misses or a landing for the same change.
fn miss_settled(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    intent: &str,
    project: &str,
    closure: &str,
) -> bool {
    misses::miss_settled(records, admits, me, intent, project, closure)
}

/// The change an intent is about, from its own atom or any landing event that names it.
fn intent_change(records: &[(Cid, FlowRecord)], intent: &Cid) -> Option<String> {
    records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Intent(atom)
            if cid == intent
                && atom.resource_spec.classified_as.first().map(String::as_str)
                    == Some(INTENT_TAG) =>
        {
            atom.resource_spec.classified_as.get(1).cloned()
        }
        FlowRecord::Event(event)
            if event.resource == *intent
                && intend::slot(&event.classified_as, MEASURE_SLOT_PREFIX)
                    == Some(LANDING_MEASURE) =>
        {
            intend::slot(&event.classified_as, &format!("{ENV_SLOT_PREFIX}change="))
                .filter(|change| !change.is_empty())
                .map(str::to_string)
        }
        _ => None,
    })
}

fn commitment_slots(
    change: &str,
    request: &CarryRequest<'_>,
    miss: &Cid,
    attribution: &super::note::Attribution,
) -> Vec<String> {
    let mut slots = vec![
        CARRY_TAG.to_string(),
        change.to_string(),
        format!("project:{}", request.project),
        format!("closure:{}={}", request.project, request.closure),
        format!("miss:{miss}"),
    ];
    attribution.append_slots(&mut slots);
    slots
}

/// Whether a Commitment is one of this module's carry claims, rather than merely any
/// Commitment that happens to be present in the local flow log.
pub(crate) fn is_carry_claim(commitment: &Commitment) -> bool {
    commitment.action == ReaVerb::Produce
        && commitment
            .resource_spec
            .classified_as
            .first()
            .is_some_and(|slot| slot == CARRY_TAG)
}

fn receipt_from_live(
    root: &Path,
    carry: &LiveCarry,
    records: &[(Cid, FlowRecord)],
    appended: bool,
) -> CarryReceipt {
    let event = records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Event(event) if cid.to_string() == carry.event => Some(event),
        _ => None,
    });
    let env = |key: &str| {
        event.and_then(|event| {
            intend::slot(&event.classified_as, &format!("{ENV_SLOT_PREFIX}{key}="))
        })
    };
    CarryReceipt {
        intent: carry.intent.clone(),
        project: carry.project.clone(),
        closure: carry.closure.clone(),
        miss: carry.miss.clone(),
        commitment: carry.commitment.clone(),
        event: carry.event.clone(),
        valid_until: carry.valid_until,
        at: env("at").map(str::to_string),
        dseq: env("dseq").and_then(|raw| raw.parse().ok()),
        store: intend::store_name(root),
        appended,
        grant: env("grant").map(str::to_string),
        declined: env("declined").map(str::to_string),
        missing: env("missing").map(str::to_string),
    }
}

fn parse_cid(raw: &str, flag: &str) -> FlowResult<Cid> {
    raw.parse().map_err(|_| {
        FlowError::InvalidArguments(format!("{flag} `{raw}` is not a content identifier"))
    })
}

fn validate_project(raw: &str) -> FlowResult<()> {
    let ok = !raw.is_empty()
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok {
        Ok(())
    } else {
        Err(FlowError::InvalidArguments(format!(
            "--project needs a gate project name ([A-Za-z0-9._-]+), got `{raw}`"
        )))
    }
}

fn validate_closure(raw: &str) -> FlowResult<()> {
    if intend::is_hex(raw) {
        Ok(())
    } else {
        Err(FlowError::InvalidArguments(format!(
            "--closure needs a lowercase hexadecimal closure key, got `{raw}`"
        )))
    }
}

/// An execution root names one commit: 40 (SHA-1) to 64 (SHA-256) lowercase hex characters.
fn validate_exec_root(raw: &str) -> FlowResult<()> {
    if (40..=64).contains(&raw.len()) && intend::is_hex(raw) {
        Ok(())
    } else {
        Err(FlowError::InvalidArguments(format!(
            "--exec-root needs a commit of 40 to 64 lowercase hexadecimal characters, got `{raw}`"
        )))
    }
}

fn validate_one_line(raw: &str, flag: &str) -> FlowResult<()> {
    if raw.is_empty() || raw.contains(['\n', '\r', ',']) {
        Err(FlowError::InvalidArguments(format!(
            "{flag} must be one nonempty line"
        )))
    } else {
        Ok(())
    }
}

fn rfc3339(unix_s: u64) -> String {
    i64::try_from(unix_s)
        .ok()
        .and_then(|secs| DateTime::<Utc>::from_timestamp(secs, 0))
        .map_or_else(
            || unix_s.to_string(),
            |at| at.to_rfc3339_opts(SecondsFormat::Secs, true),
        )
}

/// This device's clock, unix milliseconds.
fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
        })
}

fn short(raw: &str) -> String {
    raw.parse::<Cid>().map_or_else(
        |_| {
            if raw.len() > 16 {
                format!("{}…", &raw[..16])
            } else {
                raw.to_string()
            }
        },
        |cid| super::short_cid(&cid),
    )
}

#[cfg(feature = "peer")]
pub(crate) use device::DeviceFold;

/// This device as its fold knows it: its did, its admission, the heads it folded and the policy
/// budgets. Read for the CLI only; the decisions above stay pure over records.
#[cfg(feature = "peer")]
mod device {
    use std::path::{Path, PathBuf};

    use eprfs_peer::{Admission, DeviceHead, HeadTable};

    use crate::actor::{channel_standing, ChannelStanding};
    use crate::device_key::{self, DeviceKey};
    use crate::peer::{peer_dir, Device, POLICY_REL};

    pub(crate) struct DeviceFold {
        pub(crate) root: PathBuf,
        pub(crate) me: Option<String>,
        pub(crate) admission: Option<Admission>,
        pub(crate) heads: Option<HeadTable>,
        pub(crate) freshness_s: Option<u64>,
        pub(crate) max_skew_s: Option<u64>,
    }

    impl DeviceFold {
        /// Read what can be read; anything unreadable is left `None`, which the decisions read as
        /// doubt (a lander runs here, a carrier sees no sibling).
        pub(crate) fn read(root: &Path) -> Self {
            let heads = peer_dir().ok().and_then(|dir| HeadTable::load(&dir).ok());
            let store_root = heads
                .as_ref()
                .and_then(|table| table.store.as_ref())
                .map_or_else(|| root.to_path_buf(), |place| place.root.clone());
            let policy = heads
                .as_ref()
                .and_then(|table| table.rules.as_ref())
                .map_or_else(|| root.join(POLICY_REL), |rules| rules.policy.clone());
            let (freshness_s, max_skew_s) = channel_budgets(&policy);
            let (me, admission) = standing(&store_root);
            Self {
                root: store_root,
                me,
                admission,
                heads,
                freshness_s,
                max_skew_s,
            }
        }

        pub(crate) fn admits(&self, device: &str) -> bool {
            self.admission
                .as_ref()
                .is_some_and(|admission| admission.admits_device(device))
        }

        /// The admitted devices beside this one.
        pub(crate) fn others(&self) -> Vec<&str> {
            self.admission
                .iter()
                .flat_map(Admission::devices)
                .filter(|device| self.me.as_deref() != Some(*device))
                .collect()
        }

        /// Latest authenticated announcement and its local fold, from one table snapshot.
        pub(crate) fn station_head(&self, device: &str) -> Option<&DeviceHead> {
            complete_head(self.heads.as_ref()?, device)
        }

        /// When this device last folded a head from `device`, unix ms on this clock.
        pub(crate) fn last_seen_ms(&self, device: &str) -> Option<u64> {
            self.heads
                .as_ref()?
                .devices
                .get(device)
                .map(|head| head.folded_at)
        }
    }

    /// The head last folded from `device`, when it is the last one heard and nothing of the
    /// device's was refused or quarantined.
    fn complete_head<'a>(table: &'a HeadTable, device: &str) -> Option<&'a DeviceHead> {
        let head = table.devices.get(device)?;
        // A refused station record might be a withdrawal. Quarantine cannot
        // establish its class. Neither is a complete view of that origin.
        let incomplete = table.nacks.get(device).is_some_and(|n| {
            !n.refused.is_empty() || !n.unrelated.is_empty() || !n.quarantined.is_empty()
        });
        (!incomplete && table.channel.advertised.get(device) == Some(&head.seq)).then_some(head)
    }

    fn standing(root: &Path) -> (Option<String>, Option<Admission>) {
        let Some(key_file) = device_key::resolve_path()
            .ok()
            .filter(|path| path.is_file())
        else {
            return (None, None);
        };
        let Ok(key) = DeviceKey::load(&key_file) else {
            return (None, None);
        };
        let did = key.did_key();
        let Ok(ChannelStanding::Stands { handle }) = channel_standing(root, None, &did) else {
            return (None, None);
        };
        let admission = Device::open(root, Some(&handle))
            .and_then(|device| device.admission())
            .ok()
            .filter(|admission| admission.admits_device(&did));
        match admission {
            Some(admission) => (Some(did), Some(admission)),
            None => (None, None),
        }
    }

    /// `berth.channel.freshness_s` and `berth.channel.max_skew_s` from the pool policy.
    fn channel_budgets(policy: &Path) -> (Option<u64>, Option<u64>) {
        let Some(channel) = std::fs::read(policy)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value| value.get("berth")?.get("channel").cloned())
        else {
            return (None, None);
        };
        (
            channel
                .get("freshness_s")
                .and_then(serde_json::Value::as_u64),
            channel
                .get("max_skew_s")
                .and_then(serde_json::Value::as_u64),
        )
    }
}

#[cfg(test)]
mod tests;
