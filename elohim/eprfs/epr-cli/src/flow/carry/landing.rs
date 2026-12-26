//! Whether this device may accept a landing another device of its steward signed, without the forge.
//!
//! The questions are asked in this order, and the first that fails refuses: whether this workspace is
//! a device at all, whether a stop on peer landing stands or could, whether the lander is admitted and
//! its records folded whole, whether a permission another device recorded holds ([`super::landing_grant`]),
//! whether issuer and lander stood already at the commit the landing builds on, whether the lander itself
//! recorded that it offers exactly this landing ([`super::landing_offer`]), whether the receiver's
//! own copy of the checks answered yes, and whether every gate those checks name is passed with no red
//! left ([`super::landing_gates`]).
//!
//! Standing is asked twice. The roster of the commit the landing builds on is asked so that a candidate
//! cannot bring its own lander in, and the roster read now so that a device revoked since is refused.
//!
//! A landing that this device accepted already is asked about again before it is published. The questions are
//! the same but for the checks: the gates are then those whose passes its record names.
//!
//! An admission moves nothing.

use chrono::{DateTime, Utc};
use cid::Cid;
use elohim_epr_rea::FlowRecord;
use serde::{Deserialize, Serialize};

use super::landing_gates::{every_gate_passes, gates_proven_by, Gate, Heard, NoPass, Proof};
use super::landing_grant::{self, Asked, NoGrant};
use super::landing_offer::{self, NoOffer, Offer};
use super::update::{no_halt_stands, signer_is_in_view, UpdateReason};
use super::{admit::stamp, halt};

/// The closed set of answers. One admits; every other one refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum LandingReason {
    Admitted,
    /// This workspace stands on no roster.
    NotADevice,
    /// A stop on peer landing stands, whoever pulled it.
    LandingHalted,
    /// No stop is known, and something this device cannot read could be one.
    HaltViewUnknown,
    /// The roster does not admit the lander now, or the lander is this device itself.
    LanderNotAdmitted,
    /// The lander's last head is not folded whole here, or the lander is silent.
    LanderViewIncomplete,
    /// This device's clock reads earlier than its last fold from the lander.
    ClockBehindFold,
    GrantAbsent,
    /// The permission is not its issuer's own record, or not for this landing.
    GrantNotVerified,
    GrantEnded,
    GrantOutsideWindow,
    /// The roster of the commit the landing builds on could not be read.
    StandingUnknown,
    /// Issuer or lander was not admitted there, or the issuer is not admitted now.
    NotStanding,
    /// No offer of this landing is heard here yet. It may still arrive: ask again.
    OfferNotSeen,
    /// Another device than the lander recorded the offer.
    OfferNotTheLanders,
    /// It was asked whether an accepted landing still stands, and none is recorded here.
    NotRecorded,
    /// The checks gave no answer, or answered another question.
    ChecksUnavailable,
    /// A changed path is not on the list of what may land this way.
    PathsNotListed,
    /// A check refused or could not run, or none was run.
    CheckFailed,
    /// The derivation a gate would run could not be worked out.
    GateUnavailable,
    /// No signed pass heard here proves a gate.
    GateUnproven,
    RedUnanswered,
    /// The forge is away, and this device cannot go on from the predecessor without it.
    Baseline,
}

impl LandingReason {
    /// The word `--json` prints.
    fn word(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_default()
    }
}

/// What the receiver's own copy of the checks said of the change. No other key is accepted.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ChecksAnswer {
    pub answer: String,
    pub predecessor: String,
    pub candidate: String,
    pub may_land: bool,
    pub why: Vec<String>,
    pub checks: Vec<CheckRow>,
    pub gates: Vec<GateRow>,
    /// The ref of which its row `forge-tip` says that the forge gives no tip.
    #[serde(default)]
    pub forge_away: Option<String>,
}

impl ChecksAnswer {
    /// Whether the change may land and at least one check was run and none did other than pass. This
    /// says nothing of the gates.
    fn every_check_passes(&self) -> bool {
        self.may_land
            && !self.checks.is_empty()
            && self
                .checks
                .iter()
                .all(|row| row.status == CheckStatus::Pass)
    }
}

/// The one shape [`ChecksAnswer::answer`] may name.
pub(crate) const CHECKS_ANSWER: &str = "landing-checks@1";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckRow {
    pub name: String,
    pub status: CheckStatus,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum CheckStatus {
    Pass,
    Refuse,
    CannotRun,
}

/// A selected gate: its derivation, or why that could not be worked out. Never left out.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(crate) enum GateRow {
    Keyed(KeyedGate),
    Unavailable(UnavailableGate),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct KeyedGate {
    pub project: String,
    pub closure: String,
    pub method: String,
    pub input: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UnavailableGate {
    pub project: String,
    pub unavailable: String,
}

/// Whether a roster admits the device with this did.
pub(crate) type Admits<'a> = &'a dyn Fn(&str) -> bool;

/// What says that the change itself may land, and which gates it needs.
#[derive(Clone, Copy)]
pub(crate) enum Evidence<'a> {
    /// What the checks answered now, or why there is no answer.
    Checks(Result<&'a ChecksAnswer, &'a str>),
    /// The names of the passes with which this device accepted this landing before; `None` when it has
    /// no record of that.
    Accepted(Option<&'a [&'a str]>),
}

/// One landing, and the facts beside the flow log that it is judged with.
pub(crate) struct LandingRequest<'a> {
    pub lander: &'a str,
    pub grant: &'a Cid,
    pub git_ref: &'a str,
    pub predecessor: &'a str,
    pub candidate: &'a str,
    /// This device's did, when it stands on its roster.
    pub me: Option<&'a str>,
    /// Whether the roster this device reads now admits a device.
    pub admits: Admits<'a>,
    /// The same of the roster in the commit the landing builds on, or why it could not be read.
    pub admitted_before: Result<Admits<'a>, &'a str>,
    /// `human:<handle>` this device stands for.
    pub steward: &'a str,
    pub repository: &'a Cid,
    /// As `admit-update` works it out; `None` when the view of the lander is not whole.
    pub lander_folded_at: Option<u64>,
    pub halts: &'a [halt::Halt],
    pub halt_view: &'a halt::View,
    pub evidence: Evidence<'a>,
    pub now: DateTime<Utc>,
}

/// The answer, as `--json` prints it: the question restated, and what an admission relied on.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LandingDecision {
    pub admit: bool,
    pub reason: LandingReason,
    pub receiver: Option<String>,
    pub lander: String,
    pub grant: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub predecessor: String,
    pub candidate: String,
    pub as_of: String,
    /// Why it is refused: a check that failed, or what stands in the way. Empty when admitted.
    pub checks: Vec<String>,
    /// On an admission only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relied_on: Option<ReliedOn>,
    /// The admitted devices that are silent now, whose stops may not be known here.
    pub not_heard: Vec<halt::NotHeard>,
    pub not_admitted: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReliedOn {
    /// Always `clear`: no standing or unknown stop allows an admission.
    pub halts: &'static str,
    /// The devices about which that rests on a person's word at this device and not on their own.
    pub accepted_doubts: Vec<String>,
    /// The device whose permission this is.
    pub issuer: String,
    /// The lander's own record that it offers this landing, by the CID it gave it.
    pub offer: String,
    /// The names of the checks that passed.
    pub checks: Vec<String>,
    pub gates: Vec<Proof>,
}

impl LandingDecision {
    fn text(&self) -> String {
        if self.admit {
            let doubts = self.relied_on.iter().flat_map(|on| &on.accepted_doubts);
            let word: String = doubts
                .map(|device| format!("; the doubt about {device} was accepted by a person here"))
                .collect();
            format!("admitted: {} to {}{word}", self.candidate, self.git_ref)
        } else {
            format!(
                "refused: {} ({})",
                self.reason.word(),
                self.checks.join("; ")
            )
        }
    }
}

type Refusal = (LandingReason, Vec<String>);

fn refusal(reason: LandingReason, check: impl Into<String>) -> Refusal {
    (reason, vec![check.into()])
}

/// The reason a rule shared with `admit-update` refused for, in this command's words.
fn shared((reason, checks): (UpdateReason, Vec<String>)) -> Refusal {
    let reason = match reason {
        UpdateReason::LandingHalted => LandingReason::LandingHalted,
        UpdateReason::ClockBehindFold => LandingReason::ClockBehindFold,
        UpdateReason::SignerNotAdmitted => LandingReason::LanderNotAdmitted,
        UpdateReason::SignerViewIncomplete => LandingReason::LanderViewIncomplete,
        // The shared rules give no other reason. One that did would be a doubt.
        _ => LandingReason::HaltViewUnknown,
    };
    (reason, checks)
}

/// Judge one landing from `records`, this device's whole flow log. Its station envelopes are among them:
/// they grant and prove nothing, and an end or a red written as one still counts. Pure over its inputs.
pub(crate) fn judge_landing(
    records: &[(Cid, FlowRecord)],
    request: &LandingRequest<'_>,
) -> LandingDecision {
    let (reason, relied_on, checks) = match decide(records, request) {
        Ok(relied_on) => (LandingReason::Admitted, Some(relied_on), Vec::new()),
        Err((reason, checks)) => (reason, None, checks),
    };
    LandingDecision {
        admit: relied_on.is_some(),
        reason,
        receiver: request.me.map(str::to_string),
        lander: request.lander.to_string(),
        grant: request.grant.to_string(),
        git_ref: request.git_ref.to_string(),
        predecessor: request.predecessor.to_string(),
        candidate: request.candidate.to_string(),
        as_of: stamp(request.now),
        checks,
        relied_on,
        not_heard: request.halt_view.not_heard.clone(),
        not_admitted: request.halt_view.not_admitted.clone(),
    }
}

fn decide(
    records: &[(Cid, FlowRecord)],
    request: &LandingRequest<'_>,
) -> Result<ReliedOn, Refusal> {
    let Some(me) = request.me else {
        return Err(refusal(
            LandingReason::NotADevice,
            "this workspace stands on its roster",
        ));
    };
    no_halt_stands(request.halts, request.halt_view).map_err(shared)?;
    if !(request.admits)(request.lander) {
        return Err(refusal(
            LandingReason::LanderNotAdmitted,
            "the roster admits the lander",
        ));
    }
    signer_is_in_view(
        request.lander,
        me,
        request.lander_folded_at,
        request.halt_view,
        request.now,
    )
    .map_err(shared)?;
    let terms = landing_grant::read(
        records,
        &Asked {
            grant: request.grant,
            lander: request.lander,
            git_ref: request.git_ref,
            me,
            steward: request.steward,
            repository: request.repository,
            now: request.now,
        },
    )
    .map_err(|(reason, check)| {
        let reason = match reason {
            NoGrant::Absent => LandingReason::GrantAbsent,
            NoGrant::NotVerified => LandingReason::GrantNotVerified,
            NoGrant::Ended => LandingReason::GrantEnded,
            NoGrant::OutsideWindow => LandingReason::GrantOutsideWindow,
        };
        refusal(reason, check)
    })?;
    both_stand(&terms.issuer, request)?;
    let offer = landing_offer::read(
        records,
        &Offer {
            grant: request.grant,
            git_ref: request.git_ref,
            predecessor: request.predecessor,
            candidate: request.candidate,
        },
        request.lander,
        me,
    )
    .map_err(|why| match why {
        NoOffer::NotSeen => refusal(
            LandingReason::OfferNotSeen,
            "the lander's offer of this landing is heard here; if it was made, ask again",
        ),
        NoOffer::NotTheLanders => refusal(
            LandingReason::OfferNotTheLanders,
            "the lander itself recorded the offer",
        ),
    })?;
    let heard = Heard {
        me,
        admits: request.admits,
        judge: &crate::peer::verdict_derivation::judge,
    };
    let (checks, gates) = match request.evidence {
        Evidence::Checks(answer) => checks_pass(answer, request)?,
        Evidence::Accepted(None) => {
            return Err(refusal(
                LandingReason::NotRecorded,
                "this device has no record that it accepted this landing",
            ))
        }
        Evidence::Accepted(Some(passes)) => {
            let gates = gates_proven_by(records, passes, &heard).map_err(|names| {
                let lost =
                    |name| format!("the pass {name}, on which it was accepted, proves nothing now");
                let why = names.into_iter().map(lost).collect();
                (LandingReason::GateUnproven, why)
            })?;
            (Vec::new(), gates)
        }
    };
    let gates =
        every_gate_passes(records, request.candidate, &gates, &heard).map_err(|why| match why {
            NoPass::RedUnanswered(names) => (
                LandingReason::RedUnanswered,
                names
                    .into_iter()
                    .map(|name| format!("a fresh signed pass answers the red {name}"))
                    .collect(),
            ),
            NoPass::Unproven(projects) => (
                LandingReason::GateUnproven,
                projects
                    .into_iter()
                    .map(|project| format!("a signed pass heard here proves {project}"))
                    .collect(),
            ),
        })?;
    Ok(ReliedOn {
        halts: "clear",
        accepted_doubts: request.halt_view.accepted.clone(),
        issuer: terms.issuer,
        offer: offer.to_string(),
        checks,
        gates,
    })
}

/// Issuer and lander are admitted by the roster the landing builds on, and the issuer now too. The
/// lander's standing now is asked before its records are read.
fn both_stand(issuer: &str, request: &LandingRequest<'_>) -> Result<(), Refusal> {
    let before = request.admitted_before.map_err(|cause| {
        refusal(
            LandingReason::StandingUnknown,
            format!("the roster in the commit the landing builds on is readable ({cause})"),
        )
    })?;
    let failed: Vec<String> = [
        (before(issuer), "the grant's issuer was admitted before"),
        (
            before(request.lander),
            "the grant's lander was admitted before",
        ),
        (
            (request.admits)(issuer),
            "the grant's issuer is admitted now",
        ),
    ]
    .into_iter()
    .filter(|(holds, _)| !holds)
    .map(|(_, check)| check.to_string())
    .collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err((LandingReason::NotStanding, failed))
    }
}

/// The names of the checks that passed, and the gates to prove.
fn checks_pass(
    answer: Result<&ChecksAnswer, &str>,
    request: &LandingRequest<'_>,
) -> Result<(Vec<String>, Vec<Gate>), Refusal> {
    let unavailable = |cause: &str| {
        refusal(
            LandingReason::ChecksUnavailable,
            format!("this device's own checks answered for this landing ({cause})"),
        )
    };
    let said = answer.map_err(unavailable)?;
    if said.answer != CHECKS_ANSWER {
        return Err(unavailable("the answer is of another kind"));
    }
    if said.predecessor != request.predecessor || said.candidate != request.candidate {
        return Err(unavailable("the answer names other commits"));
    }
    if !said.may_land {
        let mut why = said.why.clone();
        if why.is_empty() {
            why.push("the checks say the change may land".into());
        }
        return Err((LandingReason::PathsNotListed, why));
    }
    let failed: Vec<String> = said
        .checks
        .iter()
        .filter(|row| row.status != CheckStatus::Pass)
        .map(|row| {
            format!(
                "the check {} passes ({:?}: {})",
                row.name, row.status, row.detail
            )
        })
        .collect();
    if !failed.is_empty() {
        return Err((LandingReason::CheckFailed, failed));
    }
    if said.checks.is_empty() {
        return Err(refusal(
            LandingReason::CheckFailed,
            "at least one check was run",
        ));
    }
    let (mut gates, mut without) = (Vec::new(), Vec::new());
    for row in &said.gates {
        match row {
            GateRow::Keyed(gate) => gates.push(Gate {
                project: gate.project.clone(),
                closure: gate.closure.clone(),
                method: gate.method.clone(),
                input: gate.input.clone(),
            }),
            GateRow::Unavailable(gate) => without.push(format!(
                "the derivation of the gate {} is known ({})",
                gate.project, gate.unavailable
            )),
        }
    }
    if without.is_empty() {
        let names = said.checks.iter().map(|row| row.name.clone()).collect();
        Ok((names, gates))
    } else {
        Err((LandingReason::GateUnavailable, without))
    }
}

mod away;
pub(in crate::flow) mod command;
mod hold;
mod mode;
mod moving;
mod programs;
#[cfg(test)]
mod tests;
