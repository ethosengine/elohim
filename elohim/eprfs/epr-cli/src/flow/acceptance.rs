//! Appointed experiential acceptance: additive notes, with shared admission/read validation.
//! These local claims establish accountability, not cryptographic peer qualification.
use std::path::Path;
use std::rc::Rc;

use cid::Cid;
use elohim_epr_rea::{ActorStore, Commitment, FlowEvent, FlowRecord, ReaVerb};
use serde::Deserialize;

use super::station_crossing::household::{CrossedCommitment, Household};
use super::{body_cid_of_file, confine_under, rel_to_root, FlowError, FlowResult};

/// Optional slots on existing notes. Empty options preserve the historical encoding.
#[derive(Debug, Default, Clone)]
pub struct AcceptanceOptions {
    pub appoint: Option<String>,
    pub bind_actor: Option<String>,
    pub purpose: Option<String>,
    pub appointment: Option<String>,
    pub fulfillment: Option<String>,
    pub review: Option<String>,
    pub report: Option<String>,
    pub supersedes: Option<String>,
    /// A ruling that clears a stale reading (the station-identity design's §6; design 2026-12-10
    /// §8, `adopt --seal`): the wording digest the commitment's work was checked against. Only on
    /// a ruling, on an exact commitment, under a registered session.
    pub wording: Option<String>,
}

pub(super) fn refused(message: impl Into<String>) -> FlowError {
    FlowError::InvalidArguments(format!("acceptance: {}", message.into()))
}

/// Read an additive metadata slot. Validation rejects duplicates before trusting it.
pub fn slot<'a>(event: &'a FlowEvent, prefix: &str) -> Option<&'a str> {
    event
        .classified_as
        .iter()
        .find_map(|s| s.strip_prefix(prefix))
}

fn cid(raw: &str) -> FlowResult<Cid> {
    raw.parse()
        .map_err(|_| refused(format!("invalid CID `{raw}`")))
}

fn required<'a>(event: &'a FlowEvent, prefix: &str) -> FlowResult<&'a str> {
    slot(event, prefix)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| refused(format!("missing {prefix}")))
}

fn commitment<'a>(records: &'a [(Cid, FlowRecord)], id: &Cid) -> FlowResult<&'a Commitment> {
    records
        .iter()
        .find_map(|(c, r)| match r {
            FlowRecord::Commitment(v) if c == id => Some(v),
            _ => None,
        })
        .ok_or_else(|| refused("target must be one exact recorded commitment"))
}

fn event<'a>(records: &'a [(Cid, FlowRecord)], id: &Cid) -> FlowResult<&'a FlowEvent> {
    records
        .iter()
        .find_map(|(c, r)| match r {
            FlowRecord::Event(v) if c == id => Some(v),
            _ => None,
        })
        .ok_or_else(|| refused(format!("event reference not found: {id}")))
}

fn actor_identity(root: &Path, id: &Cid) -> FlowResult<String> {
    if !super::plane::actors_present(root) {
        return Err(refused("registered actor claim required"));
    }
    actor_claims(root)?
        .into_iter()
        .find(|(c, _)| c == id)
        .map(|(_, claim)| claim.claimed.0)
        .ok_or_else(|| refused("actor claim is not registered"))
}

/// Every registered actor claim: the actor store opened and its whole log decoded, timed as one
/// leg so a read can say how many decodes it made.
pub(super) fn actor_claims(root: &Path) -> FlowResult<Vec<(Cid, elohim_epr_rea::ActorClaim)>> {
    let _leg = super::timing::leg("actor-store.decode");
    Ok(super::plane::open_actors(root)?.claims()?)
}

/// The main checkout, when `root` is a linked worktree of it; `Ok(None)` in the main checkout
/// itself. When the worktree's `.git` pointer cannot establish a main checkout (an unreadable
/// `commondir`, a common directory that no checkout answers for), this is an error, and
/// appointment and acceptance refuse: the guard fails closed (P2b ruling 8). Resolved by the one
/// resolver, [`crate::git::main_checkout`]; a plain directory or a submodule is its own main, and
/// a submodule is the main of its own linked worktrees.
pub(crate) fn linked_worktree_main(root: &Path) -> Result<Option<std::path::PathBuf>, String> {
    let main = crate::git::main_checkout(root).map_err(|why| {
        format!(
            "{why}; an appointment or an acceptance is judged against the main checkout's \
             tree, never a branch's bytes"
        )
    })?;
    let same = main == root || root.canonicalize().is_ok_and(|root| root == main);
    Ok((!same).then_some(main))
}

/// Native eligibility projection. It resolves exact local claims, never peer qualification.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AttributionEligibility {
    pub eligible: bool,
    pub actor_claim: Option<String>,
    pub witness: Option<String>,
    pub issues: Vec<String>,
}

pub fn attribution_eligibility(
    root: &(impl EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    target: &Cid,
) -> AttributionEligibility {
    match implementer_attribution(root, records, target) {
        Ok((actor, witness)) => AttributionEligibility {
            eligible: true,
            actor_claim: Some(actor.to_string()),
            witness: witness.map(|cid| cid.to_string()),
            issues: vec![],
        },
        Err(error) => AttributionEligibility {
            eligible: false,
            actor_claim: None,
            witness: None,
            issues: vec![error.to_string()],
        },
    }
}

/// The registered actor claim a commitment is bound to: its direct `actor-claim:` pin, or one
/// valid `--bind-actor` ruling on it. The one rule the acceptance replay applies, shared with the
/// fulfil verb so the two never disagree about who may discharge a station.
pub(crate) fn bound_claim(
    root: &(impl EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    target: &Cid,
) -> FlowResult<Cid> {
    implementer_attribution(root, records, target).map(|(claim, _)| claim)
}

/// Exact original pin or one explicit additive binding; no name matching or newest-wins.
/// Session rollover does not rewrite a historical claim that was current at admission.
fn implementer_attribution(
    root: &(impl EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    target: &Cid,
) -> FlowResult<(Cid, Option<Cid>)> {
    let promise = commitment(records, target)?;
    let pins: Vec<_> = promise
        .resource_spec
        .classified_as
        .iter()
        .filter_map(|s| s.strip_prefix("actor-claim:"))
        .collect();
    if pins.len() > 1 {
        return Err(refused("duplicate implementer actor-claim:"));
    }
    let bindings: Vec<_> = records
        .iter()
        .filter_map(|(id, record)| match record {
            FlowRecord::Event(event)
                if event.resource == *target && slot(event, "bind-actor:").is_some() =>
            {
                Some((*id, event))
            }
            _ => None,
        })
        .collect();
    // Do not filter invalid purported authority away, even when a direct pin exists.
    for (_, binding) in &bindings {
        validate_binding(root, records, binding)?;
    }
    if let Some(pin) = pins.first() {
        let actor = cid(pin)?;
        if root.actor_identity(&actor)? != promise.provider.0 {
            return Err(refused(
                "implementer actor claim differs from original provider",
            ));
        }
        return Ok((actor, None));
    }
    match bindings.as_slice() {
        [] => Err(refused("implementer has no exact registered actor claim; an explicit --bind-actor ruling is required")),
        [(witness, binding)] => Ok((cid(required(binding, "bind-actor:")?)?, Some(*witness))),
        _ => Err(refused("conflicting attribution witnesses; one exact binding ruling is required")),
    }
}

fn validate_binding(
    root: &(impl EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    binding: &FlowEvent,
) -> FlowResult<()> {
    validate_note_shape(binding)?;
    if binding.classified_as.first().map(String::as_str) != Some("run:ruling")
        || [
            "appoint:",
            "purpose:",
            "appointment:",
            "fulfillment:",
            "review:",
            "report-path:",
            "report-cid:",
            "supersedes:",
            "implementer-binding:",
            "verdict:",
            "closes:",
            "switched-to:",
            "measure:",
        ]
        .iter()
        .any(|prefix| slot(binding, prefix).is_some())
        || binding.process.is_some()
        || !matches!(&binding.quantity, elohim_epr_rea::Magnitude::Count { value, unit }
            if *value == 1.0 && unit == "run-note")
    {
        return Err(refused(
            "actor binding must be an attribution-only non-discharging ruling",
        ));
    }
    if required(binding, "reason:")?.trim().is_empty()
        || binding.receiver != root.repository_agent()?
        || binding.in_scope_of != super::repository::scope_of(&root.repository_agent()?)?
    {
        return Err(refused(
            "actor binding needs an authored reason and the original repository note scope",
        ));
    }
    let promise = commitment(records, &binding.resource)?;
    if promise
        .resource_spec
        .classified_as
        .iter()
        .any(|s| s.starts_with("actor-claim:"))
    {
        return Err(refused(
            "actor binding cannot override an original actor-claim pin",
        ));
    }
    let actor = cid(required(binding, "bind-actor:")?)?;
    if cid(required(binding, "actor-claim:")?)? != actor
        || root.actor_identity(&actor)? != promise.provider.0
        || binding.provider.0 != promise.provider.0
        || cid(required(binding, "scope-cid:")?)? != promise.in_scope_of
    {
        return Err(refused(
            "actor binding author, original provider, claim or scope differs",
        ));
    }
    Ok(())
}

/// Explicit evidence boundary shared by repository commands and immutable views.
/// Missing resources remain errors; implementations must never fetch implicitly.
pub trait EvidenceResources {
    fn read_text(&self, path: &str) -> FlowResult<String>;
    fn actor_identity(&self, id: &Cid) -> FlowResult<String>;
    /// The session a registered actor claim scopes. Where claims are not captured with their
    /// sessions, independence by session is unobservable and the reader says so.
    fn actor_session(&self, id: &Cid) -> FlowResult<String> {
        Err(FlowError::Unavailable(format!(
            "actor claim session not captured: {id}"
        )))
    }
    /// Private feedback is supplied explicitly. Captured views never fall back to device files.
    fn feedback_entry(&self, id: &Cid) -> FlowResult<elohim_epr_rea::feedback::Entry> {
        Err(FlowError::Unavailable(format!(
            "private feedback resource not captured: {id}"
        )))
    }
    /// The declared repository agent, read through this same boundary.
    fn repository_agent(&self) -> FlowResult<elohim_epr_rea::AgentRef> {
        let text = self.read_text(super::repository::DECLARATION)?;
        super::repository::parse_repository_agent(Path::new(super::repository::DECLARATION), &text)
    }
    /// What admitted siblings recorded on this device's commitments (Review-crosses). A captured
    /// view reads none: it never falls back to device files.
    fn household(&self) -> Option<Rc<Household>> {
        None
    }
    /// The device a crossed actor claim was recorded on; `None` for a claim of this device.
    fn actor_device(&self, _id: &Cid) -> Option<String> {
        None
    }
}

/// Evidence resources with the household's crossed actor claims beside the local ones: a claim
/// registered here answers from here; a claim an admitted sibling's bound record names answers
/// from that record, and says which device it came from.
pub(super) struct WithHousehold<'a, R: ?Sized> {
    inner: &'a R,
    household: &'a Household,
}

impl<'a, R: EvidenceResources + ?Sized> WithHousehold<'a, R> {
    pub(super) fn new(inner: &'a R, household: &'a Household) -> Self {
        WithHousehold { inner, household }
    }
}

impl<R: EvidenceResources + ?Sized> EvidenceResources for WithHousehold<'_, R> {
    fn read_text(&self, path: &str) -> FlowResult<String> {
        self.inner.read_text(path)
    }
    fn actor_identity(&self, id: &Cid) -> FlowResult<String> {
        self.inner.actor_identity(id).or_else(|error| {
            self.household
                .actor(id)
                .map(|actor| actor.identity.clone())
                .ok_or(error)
        })
    }
    fn actor_session(&self, id: &Cid) -> FlowResult<String> {
        self.inner.actor_session(id).or_else(|error| {
            self.household
                .actor(id)
                .map(|actor| actor.session.clone())
                .ok_or(error)
        })
    }
    fn feedback_entry(&self, id: &Cid) -> FlowResult<elohim_epr_rea::feedback::Entry> {
        self.inner.feedback_entry(id)
    }
    fn repository_agent(&self) -> FlowResult<elohim_epr_rea::AgentRef> {
        self.inner.repository_agent()
    }
    fn actor_device(&self, id: &Cid) -> Option<String> {
        if self.inner.actor_identity(id).is_ok() {
            return None;
        }
        self.household.actor(id).map(|actor| actor.device.clone())
    }
}

impl EvidenceResources for Path {
    fn read_text(&self, path: &str) -> FlowResult<String> {
        let root = std::fs::canonicalize(self)?;
        let path = confine_under(&root, &root.join(path))?;
        Ok(std::fs::read_to_string(path)?)
    }
    fn actor_identity(&self, id: &Cid) -> FlowResult<String> {
        actor_identity(self, id)
    }
    fn actor_session(&self, id: &Cid) -> FlowResult<String> {
        if !super::plane::actors_present(self) {
            return Err(refused("registered actor claim required"));
        }
        actor_claims(self)?
            .into_iter()
            .find(|(c, _)| c == id)
            .map(|(_, claim)| claim.session)
            .ok_or_else(|| refused("actor claim is not registered"))
    }
    fn feedback_entry(&self, id: &Cid) -> FlowResult<elohim_epr_rea::feedback::Entry> {
        let _leg = super::timing::leg("feedback-store.decode");
        let policy = crate::feedback::load_policy(self).map_err(|error| {
            FlowError::Unavailable(format!("contextual feedback policy unavailable: {error}"))
        })?;
        super::plane::open_feedback(self, policy)?
            .read()?
            .into_iter()
            .find(|entry| entry.cid == *id)
            .ok_or_else(|| {
                FlowError::Unavailable(format!(
                    "feedback not retained: {id}; absent or reclaimed history is unknown"
                ))
            })
    }
    fn household(&self) -> Option<Rc<Household>> {
        Some(super::station_crossing::household::read(self))
    }
}

impl EvidenceResources for std::path::PathBuf {
    fn read_text(&self, path: &str) -> FlowResult<String> {
        self.as_path().read_text(path)
    }
    fn actor_identity(&self, id: &Cid) -> FlowResult<String> {
        self.as_path().actor_identity(id)
    }
    fn feedback_entry(&self, id: &Cid) -> FlowResult<elohim_epr_rea::feedback::Entry> {
        self.as_path().feedback_entry(id)
    }
    fn household(&self) -> Option<Rc<Household>> {
        self.as_path().household()
    }
}

/// The pin a seat's verdict or appointment on another device's commitment is recorded with: the
/// commitment's current fulfilment as the household reads it, from the bound, gap-free prefix of
/// its home device's chain and in that chain's order, never in the order its envelopes arrived
/// (review of 627ffe224a07, E2).
fn judged(target: &CrossedCommitment) -> String {
    format!(
        "{}{}",
        super::station_crossing::JUDGED_SLOT,
        target.fulfilment
    )
}

fn independent_actor(
    root: &(impl EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    target: &Cid,
    actor: &Cid,
) -> FlowResult<String> {
    let promise = commitment(records, target)?;
    let (implementer, _) = implementer_attribution(root, records, target)?;
    let identity = root.actor_identity(actor)?;
    let implementer_identity = root.actor_identity(&implementer)?;
    // Across devices the role title is not consulted (ruling of 2026-12-21): the criterion the
    // crossed record met stands in for it (`household::CRITERION_IN_FORCE`).
    if implementer_identity != promise.provider.0
        || implementer == *actor
        || (identity == promise.provider.0 && root.actor_device(actor).is_none())
    {
        return Err(refused(
            "acceptor must be independent of the attributed implementer",
        ));
    }
    Ok(identity)
}

#[derive(Debug, Deserialize)]
struct Report {
    intent: String,
    revision: String,
    environment: String,
    actions: Vec<String>,
    observations: Vec<String>,
    evidence: Vec<Evidence>,
    limitations: Vec<String>,
}
#[derive(Debug, Deserialize)]
struct Evidence {
    path: String,
    cid: String,
}

/// Explicit byte dependencies of an acceptance report; discovery does not validate acceptance.
pub fn report_dependencies(text: &str) -> FlowResult<Vec<String>> {
    let report: Report = serde_json::from_str(text)?;
    Ok(report.evidence.into_iter().map(|e| e.path).collect())
}

fn pinned_file(root: &Path, path: &str, pin: Option<&str>) -> FlowResult<(String, Cid)> {
    let _leg = super::timing::leg("evidence.report-read");
    let root = std::fs::canonicalize(root)?;
    let path = confine_under(&root, &root.join(path))?;
    if !path.is_file() {
        return Err(refused("evidence must resolve to a file"));
    }
    let actual = body_cid_of_file(&path)
        .ok_or_else(|| refused("evidence must be readable UTF-8 body content"))?;
    if let Some(pin) = pin {
        if cid(pin)? != actual {
            return Err(refused(format!("evidence changed: {}", path.display())));
        }
    }
    Ok((rel_to_root(&root, &path), actual))
}

fn validate_report(
    root: &(impl EvidenceResources + ?Sized),
    path: &str,
    pin: &str,
    fulfillment_resource: &Cid,
) -> FlowResult<()> {
    let text = root.read_text(path)?;
    if super::body_cid(&text) != cid(pin)? {
        return Err(refused(format!("evidence changed: {path}")));
    }
    let report: Report = serde_json::from_str(&text)?;
    if [&report.intent, &report.revision, &report.environment]
        .iter()
        .any(|s| s.trim().is_empty())
        || report.actions.is_empty()
        || report.observations.is_empty()
        || report.evidence.is_empty()
        || report
            .actions
            .iter()
            .chain(&report.observations)
            .chain(&report.limitations)
            .any(|s| s.trim().is_empty())
    {
        return Err(refused("report needs intent, revision, environment, actions, observations, evidence and explicit limitations array"));
    }
    if !report
        .evidence
        .iter()
        .any(|e| e.cid == fulfillment_resource.to_string())
    {
        return Err(refused("report evidence must pin the fulfillment resource"));
    }
    for evidence in report.evidence {
        if super::body_cid(&root.read_text(&evidence.path)?) != cid(&evidence.cid)? {
            return Err(refused(format!("evidence changed: {}", evidence.path)));
        }
    }
    Ok(())
}

impl AcceptanceOptions {
    /// Build metadata before actor/steward trailers; validation runs on the completed event.
    pub(crate) fn slots(
        &self,
        root: &Path,
        records: &[(Cid, FlowRecord)],
        target: &Cid,
        kind: &str,
    ) -> FlowResult<Vec<String>> {
        let has_acceptance = self.purpose.is_some()
            || self.appointment.is_some()
            || self.fulfillment.is_some()
            || self.review.is_some()
            || self.report.is_some()
            || self.supersedes.is_some();
        if let Some(digest) = &self.wording {
            if kind != "run:ruling"
                || has_acceptance
                || self.appoint.is_some()
                || self.bind_actor.is_some()
            {
                return Err(refused(
                    "--wording belongs only to a ruling that clears a stale station claim",
                ));
            }
            let hex = digest.strip_prefix("sha256:").unwrap_or(digest);
            if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(refused(format!(
                    "--wording `{digest}` is no wording digest"
                )));
            }
            commitment(records, target)?;
            return Ok(vec![format!("wording:{digest}")]);
        }
        if let Some(actor) = &self.bind_actor {
            if kind != "run:ruling" || has_acceptance || self.appoint.is_some() {
                return Err(refused(
                    "--bind-actor belongs only to an attribution-only ruling",
                ));
            }
            cid(actor)?;
            return Ok(vec![
                format!("bind-actor:{actor}"),
                format!("scope-cid:{}", commitment(records, target)?.in_scope_of),
            ]);
        }
        if let Some(actor) = &self.appoint {
            if kind != "run:ruling" || has_acceptance {
                return Err(refused("--appoint belongs only to a ruling"));
            }
            // The appointee may be a seat of another admitted device (Review-crosses).
            let household = super::station_crossing::household::read(root);
            let resources = WithHousehold::new(root, &household);
            independent_actor(&resources, records, target, &cid(actor)?)?;
            let mut slots = vec![format!("appoint:{actor}")];
            if let (_, Some(witness)) = implementer_attribution(root, records, target)? {
                slots.push(format!("implementer-binding:{witness}"));
            }
            return Ok(slots);
        }
        if !has_acceptance {
            return Ok(vec![]);
        }
        if kind != "run:verdict" || self.purpose.as_deref() != Some("acceptance") {
            return Err(refused(
                "acceptance metadata needs --kind verdict --purpose acceptance",
            ));
        }
        let mut slots = vec!["purpose:acceptance".into()];
        for (name, value) in [
            ("appointment", &self.appointment),
            ("fulfillment", &self.fulfillment),
            ("review", &self.review),
        ] {
            let value = value
                .as_deref()
                .ok_or_else(|| refused(format!("missing --{name}")))?;
            cid(value)?;
            slots.push(format!("{name}:{value}"));
        }
        let report = self
            .report
            .as_deref()
            .ok_or_else(|| refused("missing --report"))?;
        let (path, report_cid) = pinned_file(root, report, None)?;
        slots.push(format!("report-path:{path}"));
        slots.push(format!("report-cid:{report_cid}"));
        slots.push(format!(
            "scope-cid:{}",
            commitment(records, target)?.in_scope_of
        ));
        if let Some(previous) = &self.supersedes {
            cid(previous)?;
            slots.push(format!("supersedes:{previous}"));
        }
        Ok(slots)
    }

    /// The slots of an appointment or an acceptance a seat here records on another device's
    /// commitment (Review-crosses, S2). Only what this device holds is checked here: the
    /// appointee is not the seat itself; the acceptance examines the commitment's current
    /// fulfilment as it crossed, an approved review and an appointment of this seat (each recorded
    /// here or crossed bound), and a report pinned here that pins the fulfilment's resource. The
    /// commitment's home device judges the whole replay when the record crosses back.
    /// The slots a note on another device's commitment carries beyond its kind's own. A verdict
    /// or an appointment is pinned to the fulfilment it judged ([`judged`]); an acceptance pins its
    /// links, each checked against what this device holds.
    pub(crate) fn foreign_slots(
        &self,
        root: &Path,
        records: &[(Cid, FlowRecord)],
        target: &CrossedCommitment,
        household: &Household,
        seat: &Cid,
        kind: &str,
    ) -> FlowResult<Vec<String>> {
        let has_acceptance = self.purpose.is_some()
            || self.appointment.is_some()
            || self.fulfillment.is_some()
            || self.review.is_some()
            || self.report.is_some()
            || self.supersedes.is_some();
        if self.wording.is_some() || self.bind_actor.is_some() {
            return Err(refused(
                "a ruling on another device's commitment belongs to its home device",
            ));
        }
        if let Some(actor) = &self.appoint {
            if kind != "run:ruling" || has_acceptance {
                return Err(refused("--appoint belongs only to a ruling"));
            }
            if cid(actor)? == *seat {
                return Err(refused("acceptor cannot appoint itself"));
            }
            return Ok(vec![format!("appoint:{actor}"), judged(target)]);
        }
        if !has_acceptance {
            return Ok(if kind == "run:verdict" {
                vec![judged(target)]
            } else {
                vec![]
            });
        }
        if kind != "run:verdict" || self.purpose.as_deref() != Some("acceptance") {
            return Err(refused(
                "acceptance metadata needs --kind verdict --purpose acceptance",
            ));
        }
        let pinned = |name: &str, value: &Option<String>| -> FlowResult<Cid> {
            cid(value
                .as_deref()
                .ok_or_else(|| refused(format!("missing --{name}")))?)
        };
        let appointment = pinned("appointment", &self.appointment)?;
        let fulfillment = pinned("fulfillment", &self.fulfillment)?;
        let review = pinned("review", &self.review)?;
        if fulfillment != target.fulfilment {
            return Err(refused(format!(
                "fulfillment is not the commitment's current fulfilment on its home device ({})",
                target.fulfilment
            )));
        }
        // A linked record is looked up by its full CID here and among what siblings crossed bound.
        // Not found is said apart from found and wrong (review of eaaa1163b570, T1): both refuse,
        // but an unobserved record may still cross, while a mismatch never will.
        let local = |id: &Cid| {
            records.iter().find_map(|(c, r)| match r {
                FlowRecord::Event(e) if c == id => Some(e),
                _ => None,
            })
        };
        let crossed = |id: &Cid| household.attributed_record(id);
        let unobserved = |name: &str, id: &Cid| {
            refused(format!(
                "the {name} {id} is not observed on this device yet: it is neither recorded here \
                 nor crossed here bound from an admitted sibling; fold its device's channel, then \
                 record again"
            ))
        };
        let approved_review = match (local(&review), crossed(&review)) {
            (Some(e), _) => {
                e.resource == target.commitment
                    && e.classified_as.first().map(String::as_str) == Some("run:verdict")
                    && slot(e, "verdict:") == Some("approved")
                    && slot(e, "purpose:").is_none()
            }
            (None, Some(a)) => {
                a.commitment == target.commitment
                    && a.kind == "verdict"
                    && a.verdict.as_deref() == Some("approved")
            }
            (None, None) => return Err(unobserved("review", &review)),
        };
        if !approved_review {
            return Err(refused(
                "review must be an approved technical verdict on the commitment",
            ));
        }
        let seat_text = seat.to_string();
        let appoints_seat = match (local(&appointment), crossed(&appointment)) {
            (Some(e), _) => {
                e.resource == target.commitment
                    && e.classified_as.first().map(String::as_str) == Some("run:ruling")
                    && slot(e, "appoint:") == Some(seat_text.as_str())
            }
            (None, Some(a)) => {
                a.commitment == target.commitment && a.kind == "appoint" && a.appoint == Some(*seat)
            }
            (None, None) => return Err(unobserved("appointment", &appointment)),
        };
        if !appoints_seat {
            return Err(refused(
                "appointment does not appoint this actor to this commitment",
            ));
        }
        let evidence = target
            .evidence
            .ok_or_else(|| refused("the fulfilment crossed without its resource"))?;
        let report = self
            .report
            .as_deref()
            .ok_or_else(|| refused("missing --report"))?;
        let (path, report_cid) = pinned_file(root, report, None)?;
        validate_report(root, &path, &report_cid.to_string(), &evidence)?;
        let mut slots = vec![
            "purpose:acceptance".to_string(),
            format!("appointment:{appointment}"),
            format!("fulfillment:{fulfillment}"),
            format!("review:{review}"),
            format!("report-path:{path}"),
            format!("report-cid:{report_cid}"),
            format!("scope-cid:{}", target.in_scope_of),
        ];
        if let Some(previous) = &self.supersedes {
            cid(previous)?;
            slots.push(format!("supersedes:{previous}"));
        }
        Ok(slots)
    }
}

fn validate_note_shape(current: &FlowEvent) -> FlowResult<()> {
    for prefix in [
        "appoint:",
        "bind-actor:",
        "implementer-binding:",
        "reason:",
        "steward:",
        "source:",
        "closes:",
        "switched-to:",
        "purpose:",
        "appointment:",
        "fulfillment:",
        "review:",
        "report-path:",
        "report-cid:",
        "scope-cid:",
        "supersedes:",
        "actor-claim:",
        "verdict:",
    ] {
        if current
            .classified_as
            .iter()
            .filter(|s| s.starts_with(prefix))
            .count()
            > 1
        {
            return Err(refused(format!("duplicate {prefix}")));
        }
    }
    if !matches!(&current.quantity, elohim_epr_rea::Magnitude::Count { unit, .. } if unit == "run-note")
        || current.action != ReaVerb::Cite
        || !current.fulfills.is_empty()
        || !current.satisfies.is_empty()
    {
        return Err(refused("acceptance must be a non-discharging Cite note"));
    }
    Ok(())
}

/// Immutable authority/link checks, separate from artifact availability. A lost
/// report invalidates current acceptance, not its explicit supersession history.
pub fn validate_structure(
    root: &(impl EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    current: &FlowEvent,
) -> FlowResult<()> {
    let _leg = super::timing::leg("evidence.validate-structure");
    validate_note_shape(current)?;
    if slot(current, "bind-actor:").is_some() {
        validate_binding(root, records, current)?;
        let current_id = FlowRecord::Event(current.clone()).cid()?;
        for (id, record) in records {
            if let FlowRecord::Event(other) = record {
                if other.resource == current.resource && slot(other, "bind-actor:").is_some() {
                    validate_binding(root, records, other)?;
                    if *id != current_id {
                        return Err(refused("conflicting attribution witnesses; one exact binding ruling is required"));
                    }
                }
            }
        }
        return Ok(());
    }
    if let Some(actor) = slot(current, "appoint:") {
        if current.classified_as.first().map(String::as_str) != Some("run:ruling") {
            return Err(refused("appointment is not a ruling"));
        }
        let identity = independent_actor(root, records, &current.resource, &cid(actor)?)?;
        let (_, witness) = implementer_attribution(root, records, &current.resource)?;
        match (witness, slot(current, "implementer-binding:")) {
            (Some(expected), Some(pin)) if cid(pin)? == expected => {}
            (None, None) => {}
            _ => {
                return Err(refused(
                    "appointment must pin its exact implementer-binding witness",
                ))
            }
        }
        // The same claim never appoints itself; on one device, neither does the same actor. Across
        // devices the role title is not consulted.
        let same_device =
            root.actor_device(&cid(actor)?) == slot(current, "via:").map(str::to_string);
        if (identity == current.provider.0 && same_device)
            || slot(current, "actor-claim:") == Some(actor)
        {
            return Err(refused("acceptor cannot appoint itself"));
        }
        return Ok(());
    }
    if required(current, "purpose:")? != "acceptance"
        || current.classified_as.first().map(String::as_str) != Some("run:verdict")
        || !matches!(
            required(current, "verdict:")?,
            "approved" | "changes-requested"
        )
    {
        return Err(refused("not an acceptance verdict"));
    }
    let actor = cid(required(current, "actor-claim:")?)?;
    if independent_actor(root, records, &current.resource, &actor)? != current.provider.0 {
        return Err(refused("actor claim differs from provider"));
    }
    let appointment = event(records, &cid(required(current, "appointment:")?)?)?;
    if appointment.resource != current.resource
        || required(appointment, "appoint:")? != actor.to_string()
    {
        return Err(refused(
            "appointment does not appoint this actor to this commitment",
        ));
    }
    validate_structure(root, records, appointment)?;
    let fulfillment = event(records, &cid(required(current, "fulfillment:")?)?)?;
    if fulfillment.action != ReaVerb::Produce || !fulfillment.fulfills.contains(&current.resource) {
        return Err(refused("fulfillment does not produce this commitment"));
    }
    let review = event(records, &cid(required(current, "review:")?)?)?;
    validate_note_shape(review)?;
    if review.resource != current.resource
        || review.action != ReaVerb::Cite
        || review.classified_as.first().map(String::as_str) != Some("run:verdict")
        || slot(review, "verdict:") != Some("approved")
        || slot(review, "purpose:").is_some()
    {
        return Err(refused(
            "review must be an approved technical verdict on the commitment",
        ));
    }
    station_acceptance(root, records, &current.resource, fulfillment, review)?;
    if cid(required(current, "scope-cid:")?)? != commitment(records, &current.resource)?.in_scope_of
    {
        return Err(refused("scope differs from commitment"));
    }
    if let Some(previous) = slot(current, "supersedes:") {
        let previous = event(records, &cid(previous)?)?;
        if previous.resource != current.resource
            || slot(previous, "purpose:") != Some("acceptance")
            || previous.classified_as.first().map(String::as_str) != Some("run:verdict")
        {
            return Err(refused(
                "supersedes must name acceptance on the same commitment",
            ));
        }
    }
    required(current, "report-path:")?;
    cid(required(current, "report-cid:")?)?;
    Ok(())
}

/// The acceptance replay a station commitment adds (§7.5). The examined fulfilment must be the
/// bound registered claim's own act: its provider is that claim's actor and it carries that claim.
/// The approving review must come from another registered claim, of another actor, in another
/// session, each judged on the review's PINNED claim as its record states it; the provider the
/// review names is never consulted (P2b ruling 2). Each failure reads `not established: <why>`.
///
/// Whether the commitment is a station's is read from its own slots, never from whether its
/// intent record is present (P2b ruling 3), so a partial ledger cannot switch the replay off.
fn station_acceptance(
    root: &(impl EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    target: &Cid,
    fulfillment: &FlowEvent,
    review: &FlowEvent,
) -> FlowResult<()> {
    let promise = commitment(records, target)?;
    // The one station join reconciliation uses (P2c ruling 1): a commitment whose `satisfies`
    // names a station is checked as a station commitment, and one whose slot 1 says otherwise is
    // malformed, never a commitment on no station.
    match super::stations::station_join(records, promise) {
        super::stations::StationJoin::None => return Ok(()),
        super::stations::StationJoin::Disagrees { .. } => {
            return Err(refused("not established: station label disagrees"))
        }
        super::stations::StationJoin::Station { .. } => {}
    }
    let unattributed = || refused("not established: fulfilment unattributed");
    let (bound, _) = implementer_attribution(root, records, target).map_err(|_| unattributed())?;
    let actor = root.actor_identity(&bound).map_err(|_| unattributed())?;
    let bound_text = bound.to_string();
    if fulfillment.provider.0 != actor
        || slot(fulfillment, "actor-claim:") != Some(bound_text.as_str())
    {
        return Err(unattributed());
    }
    let self_review = || refused("not established: self-review");
    let unmeasured = || refused("not established: reviewer independence unmeasured");
    let review_claim = slot(review, "actor-claim:")
        .and_then(|pin| pin.parse::<Cid>().ok())
        .ok_or_else(unmeasured)?;
    if review_claim == bound {
        return Err(self_review());
    }
    let review_actor = root
        .actor_identity(&review_claim)
        .map_err(|_| unmeasured())?;
    if review_actor == actor && root.actor_device(&review_claim).is_none() {
        return Err(self_review());
    }
    let (Ok(fulfilling_session), Ok(reviewing_session)) = (
        root.actor_session(&bound),
        root.actor_session(&review_claim),
    ) else {
        return Err(unmeasured());
    };
    if crate::session_envelope::same_session(&fulfilling_session, &reviewing_session) {
        return Err(self_review());
    }
    Ok(())
}

/// Recheck the same evidence on admission and reconciliation. Never infer fitness from fields.
pub fn validate_record(
    root: &(impl EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    current: &FlowEvent,
) -> FlowResult<()> {
    let _leg = super::timing::leg("evidence.validate-record");
    validate_structure(root, records, current)?;
    validate_artifacts(root, records, current)
}

/// Called only after validate_structure. A missing artifact must not undo a supersession.
pub(super) fn validate_artifacts(
    root: &(impl EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    current: &FlowEvent,
) -> FlowResult<()> {
    if slot(current, "appoint:").is_some() || slot(current, "bind-actor:").is_some() {
        return Ok(());
    }
    let fulfillment = event(records, &cid(required(current, "fulfillment:")?)?)?;
    validate_report(
        root,
        required(current, "report-path:")?,
        required(current, "report-cid:")?,
        &fulfillment.resource,
    )
}
