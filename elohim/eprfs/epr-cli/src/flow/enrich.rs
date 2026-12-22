//! `epr flow enrich` — append one local attestation about re-executing an existing gate verdict.
//!
//! The enriched verdict remains immutable. This writer names its exact event CID, copies the
//! project, closure and commit from that event, and appends a separate `Cite`. The gate's grade shadow
//! (`genesis/orchestrator/gate-grade.mjs`) reads the measure and lists it without checking its
//! signature; no gate decision reads it, and it is absent from the peer crossing allow-list.
//!
//! Beside each new enrichment the writer appends its signature: a second event naming the
//! enrichment's CID, signed by this device's key ([`enrichment_signing_message`]). A second record,
//! never a field, for the reason `elohim_epr_rea::RecordSignature` gives: a signature cannot sit
//! inside the bytes it signs, and a new field would re-address every enrichment already written.
//! Enrichments written before this one signed stay as they are and read as unsigned; replaying one
//! never signs it after the fact. [`read_enrichments`] verifies on read.
//!
//! What the record is not. Its signature says which device key wrote it, not that the device is
//! admitted or that the outcome is true, and it stays on this device, so it carries no authority: a
//! reader may count it, never obey it. Its outcome and method are the caller's assertion; this verb
//! checks only that the verdict it names exists in the fold and has the gate-verdict shape, not that
//! the caller re-executed anything. It lives in the flow sidecar (`.eprfs/status/flows.jsonl`), and
//! its only bound there is content deduplication: the same (verdict, kind, outcome, method, run)
//! from this device is written once.

use crate::flow::ledger_view::LocalFlowStore;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use cid::Cid;
use elohim_epr_rea::{AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb};
use serde::Serialize;

use super::measures::{self, MeasureRef, Registry};
use super::{head_commit_provenance, repository_agent, repository_scope, FlowError, FlowResult};

const ENRICHMENT_MEASURE: &str = "attestation-enrichment@1";
const GATE_VERDICT_MEASURE: &str = "gate-verdict@1";
/// Slot 0 of the event that carries an enrichment's signature. It names no measure, so the
/// crossing allow-list (keyed by measure, default deny) never admits it.
const SIGNATURE_TAG: &str = "enrichment:signature";
const SIGNATURE_UNIT: &str = "signatures";
/// Ahead of the signed CID, so this signature cannot be replayed as one over an actor record or
/// anything else that signs a bare CID.
const SIGNING_DOMAIN: &str = "elohim:flow-enrichment-signature:v1:";

/// The exact bytes a device signs for an enrichment: the domain tag, then the record's CID.
#[must_use]
pub fn enrichment_signing_message(enrichment: &Cid) -> Vec<u8> {
    format!("{SIGNING_DOMAIN}{enrichment}").into_bytes()
}

/// What the signature events in the fold say about one enrichment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "standing", rename_all = "kebab-case")]
pub enum SignatureStanding {
    /// The device the enrichment names signed its CID.
    Signed { signer: String },
    /// No signature names it, as for every enrichment written before the writer signed.
    Unsigned,
    /// Signatures name it and none is valid under the device it names.
    Invalid { reason: String },
}

/// One enrichment as read back, with its signature checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrichmentRow {
    pub cid: String,
    pub verdict: String,
    pub kind: Option<String>,
    pub outcome: Option<String>,
    pub project: Option<String>,
    pub closure: Option<String>,
    pub device: Option<String>,
    pub signature: SignatureStanding,
}

/// Every enrichment in the local fold, in record order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrichmentReading {
    pub enrichments: Vec<EnrichmentRow>,
    /// CIDs that a signature names and no enrichment in the fold has: the signed record was
    /// removed, or altered and re-addressed.
    pub orphaned: Vec<String>,
}

impl EnrichmentReading {
    /// No invalid signature and no orphaned one. An unsigned enrichment is clean.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.orphaned.is_empty()
            && !self
                .enrichments
                .iter()
                .any(|row| matches!(row.signature, SignatureStanding::Invalid { .. }))
    }

    pub fn render(&self) {
        for row in &self.enrichments {
            let standing = match &row.signature {
                SignatureStanding::Signed { signer } => format!("signed by {signer}"),
                SignatureStanding::Unsigned => "unsigned".to_string(),
                SignatureStanding::Invalid { reason } => format!("INVALID signature: {reason}"),
            };
            println!(
                "enrich   {} {} of verdict {} ({}): {standing}",
                short(&row.cid),
                row.outcome.as_deref().unwrap_or("no outcome"),
                short(&row.verdict),
                row.project.as_deref().unwrap_or("no project"),
            );
        }
        for cid in &self.orphaned {
            println!("enrich   ORPHANED signature: no enrichment {cid} is in this fold");
        }
        if self.enrichments.is_empty() && self.orphaned.is_empty() {
            println!("enrich   no enrichment in this fold");
        }
    }
}

/// Read every enrichment in this checkout's local fold and verify its signature. Appends nothing.
///
/// # Errors
///
/// When the flow log cannot be read, which includes any line whose bytes do not match its CID.
pub fn read_enrichments(root: &Path) -> FlowResult<EnrichmentReading> {
    let records = LocalFlowStore::open(root)?.records()?;
    let mut held = BTreeSet::new();
    let mut enrichments = Vec::new();
    for (cid, record) in &records {
        let Some(event) = enrichment_event(record) else {
            continue;
        };
        if !held.insert(*cid) {
            continue;
        }
        let value = |name: &str| one_slot(event, &format!("env:{name}=")).map(str::to_string);
        enrichments.push(EnrichmentRow {
            cid: cid.to_string(),
            verdict: event.resource.to_string(),
            kind: value("kind"),
            outcome: value("outcome"),
            project: value("project"),
            closure: value("closure"),
            device: value("device"),
            signature: signature_standing(&records, cid, event),
        });
    }
    let orphaned: BTreeSet<String> = records
        .iter()
        .filter_map(|(_, record)| signature_event(record))
        .filter(|event| !held.contains(&event.resource))
        .map(|event| event.resource.to_string())
        .collect();
    Ok(EnrichmentReading {
        enrichments,
        orphaned: orphaned.into_iter().collect(),
    })
}

fn enrichment_event(record: &FlowRecord) -> Option<&FlowEvent> {
    match record {
        FlowRecord::Event(event)
            if event.action == ReaVerb::Cite
                && one_slot(event, "measure:") == Some(ENRICHMENT_MEASURE) =>
        {
            Some(event)
        }
        _ => None,
    }
}

fn signature_event(record: &FlowRecord) -> Option<&FlowEvent> {
    match record {
        FlowRecord::Event(event)
            if event.classified_as.first().map(String::as_str) == Some(SIGNATURE_TAG) =>
        {
            Some(event)
        }
        _ => None,
    }
}

/// One valid signature by the named device settles it: anyone who can append here could add a bad
/// signature beside it, and that must not take a good one away.
fn signature_standing(
    records: &[(Cid, FlowRecord)],
    cid: &Cid,
    enrichment: &FlowEvent,
) -> SignatureStanding {
    let mut standing = SignatureStanding::Unsigned;
    for event in records
        .iter()
        .filter_map(|(_, record)| signature_event(record))
        .filter(|event| event.resource == *cid)
    {
        match verified_signer(event, cid, enrichment) {
            Ok(signer) => return SignatureStanding::Signed { signer },
            Err(reason) => {
                standing = SignatureStanding::Invalid {
                    reason: reason.to_string(),
                }
            }
        }
    }
    standing
}

fn verified_signer(
    event: &FlowEvent,
    cid: &Cid,
    enrichment: &FlowEvent,
) -> Result<String, &'static str> {
    let signer = one_slot(event, "signer:").ok_or("it does not name one signer")?;
    if one_slot(enrichment, "env:device=") != Some(signer) || enrichment.provider.0 != signer {
        return Err("its signer is not the device the enrichment names");
    }
    let signature = one_slot(event, "signature:")
        .and_then(crate::device_key::hex_decode_lower)
        .ok_or("its signature is not lowercase hex")?;
    if crate::device_key::verify(signer, &enrichment_signing_message(cid), &signature) {
        Ok(signer.to_string())
    } else {
        Err("it does not verify under its signer's key")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnrichmentKind {
    ReExecuted,
}

impl EnrichmentKind {
    fn parse(raw: &str) -> FlowResult<Self> {
        match raw.trim() {
            "re-executed" => Ok(Self::ReExecuted),
            "household-witnessed" | "accepted" => Err(FlowError::InvalidArguments(format!(
                "kind {} is reserved, not implemented",
                raw.trim()
            ))),
            other => Err(FlowError::InvalidArguments(format!(
                "unknown kind `{other}`"
            ))),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::ReExecuted => "re-executed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnrichmentOutcome {
    Green,
    Red,
    NotComparable,
}

impl EnrichmentOutcome {
    fn parse(raw: &str) -> FlowResult<Self> {
        match raw.trim() {
            "green" => Ok(Self::Green),
            "red" => Ok(Self::Red),
            "not-comparable" => Ok(Self::NotComparable),
            other => Err(FlowError::InvalidArguments(format!(
                "unknown outcome `{other}`; expected green|red|not-comparable"
            ))),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Green => "green",
            Self::Red => "red",
            Self::NotComparable => "not-comparable",
        }
    }
}

pub struct EnrichmentTargetRequest<'a> {
    pub verdict: Option<&'a str>,
    pub project: Option<&'a str>,
    pub closure: Option<&'a str>,
    pub from_device: Option<&'a str>,
}

pub struct EnrichmentRequest<'a> {
    pub verdict: Option<&'a str>,
    pub project: Option<&'a str>,
    pub closure: Option<&'a str>,
    pub from_device: Option<&'a str>,
    pub kind: &'a str,
    pub outcome: &'a str,
    pub method: &'a str,
    pub reason: Option<&'a str>,
    pub run: Option<&'a str>,
    pub seconds: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrichmentReceipt {
    pub appended: bool,
    pub cid: String,
    pub verdict: String,
    pub kind: String,
    pub outcome: String,
    pub project: String,
    pub closure: String,
    pub device: String,
    pub signature: SignatureStanding,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrichmentTargetReceipt {
    pub verdict: String,
    pub project: String,
    pub closure: String,
    pub commit: String,
    pub device: String,
}

impl EnrichmentReceipt {
    pub fn render(&self) {
        println!(
            "enrich   {} {} of verdict {} ({} {})",
            self.kind,
            self.outcome,
            short(&self.verdict),
            self.project,
            short(&self.closure)
        );
    }
}

impl EnrichmentTargetReceipt {
    pub fn render(&self) {
        println!(
            "enrich target {} ({} {})",
            short(&self.verdict),
            self.project,
            short(&self.closure)
        );
    }
}

#[derive(Debug, Clone)]
struct VerdictFields {
    project: String,
    closure: String,
    commit: String,
}

/// Append one enrichment, or return the existing record for the same idempotency tuple.
pub fn enrich(root: &Path, request: &EnrichmentRequest<'_>) -> FlowResult<EnrichmentReceipt> {
    let kind = EnrichmentKind::parse(request.kind)?;
    let outcome = EnrichmentOutcome::parse(request.outcome)?;
    let method = one_line(request.method, "--method")?;
    let reason = request
        .reason
        .map(|value| one_line(value, "--reason"))
        .transpose()?;
    match (outcome, reason) {
        (EnrichmentOutcome::NotComparable, None) => {
            return Err(FlowError::InvalidArguments(
                "--outcome not-comparable needs --reason <one-line reason>".into(),
            ));
        }
        (EnrichmentOutcome::Green | EnrichmentOutcome::Red, Some(_)) => {
            return Err(FlowError::InvalidArguments(
                "--reason is only valid with --outcome not-comparable".into(),
            ));
        }
        _ => {}
    }
    let run = request
        .run
        .map(|raw| {
            raw.parse::<Cid>().map(|cid| cid.to_string()).map_err(|_| {
                FlowError::InvalidArguments(format!("--run `{raw}` is not a content identifier"))
            })
        })
        .transpose()?;
    let seconds = request
        .seconds
        .map(|value| {
            if value.is_finite() && value >= 0.0 {
                Ok(canonical_number(value))
            } else {
                Err(FlowError::InvalidArguments(
                    "--seconds must be a finite nonnegative number".into(),
                ))
            }
        })
        .transpose()?;

    let measures_path = measures::default_measures(root);
    let measure = MeasureRef::parse(ENRICHMENT_MEASURE, &measures_path)?;
    let registry = Registry::open(&measures_path)?;
    if !registry.declares(&measure) {
        return Err(FlowError::InvalidArguments(format!(
            "unknown measure `{ENRICHMENT_MEASURE}` — declare it in {} before writing an enrichment",
            measures_path.display()
        )));
    }
    let unit = registry.declared_unit(&measure).ok_or_else(|| {
        FlowError::InvalidArguments(format!(
            "measure `{ENRICHMENT_MEASURE}` has no declared unit in {}",
            measures_path.display()
        ))
    })?;

    let target = EnrichmentTargetRequest {
        verdict: request.verdict,
        project: request.project,
        closure: request.closure,
        from_device: request.from_device,
    };
    let ResolvedTarget {
        records,
        receipt: resolved,
        device_key,
    } = resolve_target_with_records(root, &target)?;
    let verdict: Cid = resolved.verdict.parse().map_err(|_| {
        FlowError::InvalidArguments("resolved gate verdict is not a content identifier".into())
    })?;
    let fields = VerdictFields {
        project: resolved.project,
        closure: resolved.closure,
        commit: resolved.commit,
    };
    let device = resolved.device;
    let receipt = |appended: bool, cid: Cid, signature: SignatureStanding| EnrichmentReceipt {
        appended,
        cid: cid.to_string(),
        verdict: verdict.to_string(),
        kind: kind.as_str().to_string(),
        outcome: outcome.as_str().to_string(),
        project: fields.project.clone(),
        closure: fields.closure.clone(),
        device: device.clone(),
        signature,
    };

    if let Some((cid, FlowRecord::Event(event))) = records.iter().find(|(_, record)| {
        same_enrichment(
            record,
            &verdict,
            kind,
            outcome,
            method,
            run.as_deref(),
            &device,
        )
    }) {
        return Ok(receipt(
            false,
            *cid,
            signature_standing(&records, cid, event),
        ));
    }

    let (_, occurred_at) = head_commit_provenance(root).ok_or_else(|| {
        FlowError::InvalidArguments(format!(
            "cannot date an enrichment in `{}`: git has no HEAD commit",
            root.display()
        ))
    })?;
    let mut env = BTreeMap::from([
        ("closure", fields.closure.clone()),
        ("commit", fields.commit.clone()),
        ("device", device.clone()),
        ("kind", kind.as_str().to_string()),
        ("method", method.to_string()),
        ("outcome", outcome.as_str().to_string()),
        ("project", fields.project.clone()),
        ("verdict", verdict.to_string()),
    ]);
    if let Some(run) = run {
        env.insert("run", run);
    }
    if let Some(seconds) = seconds {
        env.insert("seconds", seconds);
    }
    if let Some(reason) = reason {
        env.insert("reason", reason.to_string());
    }
    let mut classified_as = vec![
        "run:observation".to_string(),
        ".".to_string(),
        format!("reason:{}", kind.as_str()),
        format!("measure:{ENRICHMENT_MEASURE}"),
        "value:1".to_string(),
        format!("unit:{unit}"),
    ];
    classified_as.extend(
        env.into_iter()
            .map(|(key, value)| format!("env:{key}={value}")),
    );
    let receiver = repository_agent(root)?;
    let in_scope_of = repository_scope(root)?;
    let record = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef(device.clone()),
        receiver: receiver.clone(),
        resource: verdict,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: super::note::NOTE_UNIT.to_string(),
        },
        process: None,
        in_scope_of,
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: occurred_at.clone(),
        classified_as,
    });
    let cid = record.cid()?;
    let signature = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef(device.clone()),
        receiver,
        resource: cid,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: SIGNATURE_UNIT.to_string(),
        },
        process: None,
        in_scope_of,
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at,
        classified_as: vec![
            SIGNATURE_TAG.to_string(),
            format!("signer:{device}"),
            format!(
                "signature:{}",
                eprfs_meta::hex_lower(&device_key.sign(&enrichment_signing_message(&cid)))
            ),
        ],
    });
    // Target selection and tuple lookup use the store's shared read. The exclusive transaction is
    // acquired only for the append, so a large fold never blocks unrelated readers while it is
    // being scanned.
    let mut store = LocalFlowStore::open(root)?.transaction()?;
    // One batch, the enrichment first: a write cut short leaves it unsigned, never a signature over
    // a record that is not there.
    store.append_batch(vec![record, signature])?;
    Ok(receipt(
        true,
        cid,
        SignatureStanding::Signed {
            signer: device.clone(),
        },
    ))
}

/// Resolve the immutable gate verdict a sampler will re-execute without appending anything.
pub fn resolve_target(
    root: &Path,
    request: &EnrichmentTargetRequest<'_>,
) -> FlowResult<EnrichmentTargetReceipt> {
    Ok(resolve_target_with_records(root, request)?.receipt)
}

/// A resolved target with what the writer then needs: the records it was read from, and this
/// device's key.
struct ResolvedTarget {
    records: Vec<(Cid, FlowRecord)>,
    receipt: EnrichmentTargetReceipt,
    device_key: crate::device_key::DeviceKey,
}

fn resolve_target_with_records(
    root: &Path,
    request: &EnrichmentTargetRequest<'_>,
) -> FlowResult<ResolvedTarget> {
    let selector = enrichment_target(request)?;
    let key_path = crate::device_key::resolve_path().map_err(|error| {
        FlowError::InvalidArguments(format!(
            "flow enrich cannot resolve this device's key: {error}"
        ))
    })?;
    let device_key = crate::device_key::DeviceKey::load(&key_path).map_err(|error| {
        FlowError::InvalidArguments(format!(
            "flow enrich cannot read this device's key: {error}"
        ))
    })?;
    let device = device_key.did_key();
    let store = LocalFlowStore::open(root)?;
    let records = store.records()?;
    let admits = |writer: &str| {
        crate::actor::standing_here(root).is_some_and(|standing| {
            standing.device == device
                && crate::actor::device_enrolled(root, &standing.handle, writer)
        })
    };
    let (verdict, fields) = resolve_verdict(&records, selector, &device, admits)?;
    let receipt = EnrichmentTargetReceipt {
        verdict: verdict.to_string(),
        project: fields.project,
        closure: fields.closure,
        commit: fields.commit,
        device,
    };
    Ok(ResolvedTarget {
        records,
        receipt,
        device_key,
    })
}

enum EnrichmentTarget<'a> {
    Verdict(Cid),
    Selector {
        project: &'a str,
        closure: &'a str,
        from_device: Option<&'a str>,
    },
}

fn enrichment_target<'a>(
    request: &'a EnrichmentTargetRequest<'_>,
) -> FlowResult<EnrichmentTarget<'a>> {
    match (
        request.verdict,
        request.project,
        request.closure,
        request.from_device,
    ) {
        (Some(verdict), None, None, None) => {
            verdict.parse().map(EnrichmentTarget::Verdict).map_err(|_| {
                FlowError::InvalidArguments(format!(
                    "--verdict `{verdict}` is not a content identifier"
                ))
            })
        }
        (Some(_), _, _, _) => Err(FlowError::InvalidArguments(
            "--verdict cannot be combined with --project, --closure, or --from-device".into(),
        )),
        (None, Some(project), Some(closure), from_device) => Ok(EnrichmentTarget::Selector {
            project: one_line(project, "--project")?,
            closure: one_line(closure, "--closure")?,
            from_device: from_device
                .map(|value| one_line(value, "--from-device"))
                .transpose()?,
        }),
        (None, _, _, _) => Err(FlowError::InvalidArguments(
            "enrich needs either --verdict <cid> or --project <p> --closure <key>".into(),
        )),
    }
}

/// Resolve a selector from the latest matching green in store order.
///
/// `FlowStore::records` preserves fold order. Walking it backwards deliberately defines newest as
/// latest in that order, not by clocks written on different devices.
fn resolve_verdict(
    records: &[(Cid, FlowRecord)],
    target: EnrichmentTarget<'_>,
    device: &str,
    admits: impl Fn(&str) -> bool,
) -> FlowResult<(Cid, VerdictFields)> {
    match target {
        EnrichmentTarget::Verdict(verdict) => records
            .iter()
            .find_map(|(cid, record)| {
                (cid == &verdict)
                    .then(|| gate_verdict_fields(record, device, &admits))
                    .flatten()
            })
            .map(|fields| (verdict, fields))
            .ok_or_else(|| {
                FlowError::InvalidArguments(format!(
                    "no gate-verdict@1 with CID {verdict} is in this device's fold"
                ))
            }),
        EnrichmentTarget::Selector {
            project,
            closure,
            from_device,
        } => records
            .iter()
            .rev()
            .find_map(|(cid, record)| {
                let fields = gate_verdict_fields(record, device, &admits)?;
                let FlowRecord::Event(event) = record else {
                    return None;
                };
                let source_matches = match (from_device, slots(event, "via:").as_slice()) {
                    (None, []) => true,
                    (Some(expected), [writer]) => expected == *writer,
                    _ => false,
                };
                (fields.project == project
                    && fields.closure == closure
                    && one_slot(event, "env:success=") == Some("true")
                    && source_matches)
                    .then_some((*cid, fields))
            })
            .ok_or_else(|| {
                let source = from_device.unwrap_or(device);
                FlowError::InvalidArguments(format!(
                    "no green gate-verdict@1 for {project} {closure} from {source} in this device's fold"
                ))
            }),
    }
}

fn gate_verdict_fields(
    record: &FlowRecord,
    me: &str,
    admits: impl Fn(&str) -> bool,
) -> Option<VerdictFields> {
    let FlowRecord::Event(event) = record else {
        return None;
    };
    if event.action != ReaVerb::Cite
        || one_slot(event, "measure:")? != GATE_VERDICT_MEASURE
        || one_slot(event, "reason:")? != "verdict"
    {
        return None;
    }
    match slots(event, "via:").as_slice() {
        [] => {}
        [writer] if *writer != me && admits(writer) => {}
        _ => return None,
    }
    let value = |name: &str| one_slot(event, &format!("env:{name}="));
    let project = nonempty(value("project")?)?;
    let closure = nonempty(value("closure")?)?;
    let commit = nonempty(value("commit")?)?;
    match value("success")? {
        "true" | "false" => {}
        _ => return None,
    }
    let seconds = value("seconds")?.parse::<f64>().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some(VerdictFields {
        project: project.to_string(),
        closure: closure.to_string(),
        commit: commit.to_string(),
    })
}

fn same_enrichment(
    record: &FlowRecord,
    verdict: &Cid,
    kind: EnrichmentKind,
    outcome: EnrichmentOutcome,
    method: &str,
    run: Option<&str>,
    device: &str,
) -> bool {
    let FlowRecord::Event(event) = record else {
        return false;
    };
    let verdict_text = verdict.to_string();
    event.action == ReaVerb::Cite
        && event.resource == *verdict
        && slots(event, "via:").is_empty()
        && one_slot(event, "measure:") == Some(ENRICHMENT_MEASURE)
        && one_slot(event, "env:kind=") == Some(kind.as_str())
        && one_slot(event, "env:outcome=") == Some(outcome.as_str())
        && one_slot(event, "env:method=") == Some(method)
        && one_slot(event, "env:verdict=") == Some(verdict_text.as_str())
        && one_slot(event, "env:device=") == Some(device)
        && optional_slot(event, "env:run=") == Some(run)
}

fn one_slot<'a>(event: &'a FlowEvent, prefix: &str) -> Option<&'a str> {
    let mut values = event
        .classified_as
        .iter()
        .filter_map(|slot| slot.strip_prefix(prefix));
    let value = values.next()?;
    values.next().is_none().then_some(value)
}

fn optional_slot<'a>(event: &'a FlowEvent, prefix: &str) -> Option<Option<&'a str>> {
    let values = slots(event, prefix);
    match values.as_slice() {
        [] => Some(None),
        [value] => Some(Some(*value)),
        _ => None,
    }
}

fn slots<'a>(event: &'a FlowEvent, prefix: &str) -> Vec<&'a str> {
    event
        .classified_as
        .iter()
        .filter_map(|slot| slot.strip_prefix(prefix))
        .collect()
}

fn one_line<'a>(raw: &'a str, flag: &str) -> FlowResult<&'a str> {
    let value = raw.trim();
    if value.is_empty() || value.contains(['\n', '\r']) {
        Err(FlowError::InvalidArguments(format!(
            "{flag} needs nonempty one-line text"
        )))
    } else {
        Ok(value)
    }
}

fn nonempty(raw: &str) -> Option<&str> {
    (!raw.is_empty()).then_some(raw)
}

fn canonical_number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

fn short(raw: &str) -> String {
    raw.parse::<Cid>().map_or_else(
        |_| raw.chars().take(12).collect(),
        |cid| super::short_cid(&cid),
    )
}
