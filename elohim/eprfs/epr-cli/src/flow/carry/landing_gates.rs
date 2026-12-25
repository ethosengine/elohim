//! Whether every gate a landing needs is passed, and every red heard is answered.
//!
//! A pass is a signed derivation: its record proves which method ran on which input, and its signed
//! result is a full keyed pass. It counts for a gate only when that method and input are the ones the
//! receiver worked out for the gate itself. An untyped green is a device's word and admits nothing
//! here, and neither does a pass a carrier measured under a grant.
//!
//! A red is any verdict heard here that does not state exactly one `success=true`, for the candidate
//! under any project, or for a gate's project and closure under any commit. A later green beside it
//! does not outweigh it. What answers it is a pass of the same gate and closure that was started
//! knowing the red: the run writes `env:answers=<name>` for each red it was asked to answer, and
//! `env:run=fresh`, because a reused result has seen nothing new.
//!
//! What this leaves open. The names are written beside the signature, not under it: they rest on the
//! device whose record was folded, as a red does. So does the signer: the signature proves which key
//! signed, and nothing here ties that key to the device, because the roster holds no signer rows yet.
//! No time is compared, since a verdict carries its commit's time and not its own. A red on a project no gate here covers, or on
//! another closure of one, has nothing to be answered with, and the candidate goes by the ordinary
//! push.

use std::collections::BTreeMap;

use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord};
use eprfs_peer::VIA_SLOT;
use serde::Serialize;

use super::admit::{env_values, GATE_VERDICT_MEASURE};
use super::grant::one_slot;
use super::grant_end::original_cid;
use super::update::{folding_devices, is_measurement};
use crate::artifact::gate_use::drawable;
use crate::flow::note::{MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::station_crossing::is_crossing_envelope;
use crate::peer::verdict_derivation::DerivationClaim;

/// One gate the receiver's own selector chose, with the derivation it would run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gate {
    pub project: String,
    pub closure: String,
    pub method: String,
    pub input: String,
}

/// The pass that proves one gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Proof {
    pub project: String,
    /// `<device>/<CID>` of the pass, as its own device wrote it. Where a red was answered, a pass that
    /// answered one.
    pub pass: String,
    /// Each red heard of this gate, with the pass that answered it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answered: Vec<Answered>,
}

/// One red and the pass that answered it, each by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Answered {
    pub red: String,
    pub by: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NoPass {
    /// These reds, by name, stand unanswered.
    RedUnanswered(Vec<String>),
    /// No pass heard here proves these projects.
    Unproven(Vec<String>),
}

/// What is asked, and whose records are heard.
pub(crate) struct Heard<'a> {
    pub me: &'a str,
    pub admits: &'a dyn Fn(&str) -> bool,
    /// [`crate::peer::verdict_derivation::judge`], given the device whose record it is.
    pub judge: &'a dyn Fn(&FlowEvent, &str) -> DerivationClaim,
}

/// One gate verdict heard here, and the device that recorded it.
struct Verdict<'a> {
    cid: &'a Cid,
    event: &'a FlowEvent,
    device: &'a str,
}

impl Verdict<'_> {
    fn name(&self) -> String {
        format!("{}/{}", self.device, original_cid(self.cid, self.event))
    }

    /// The one value of an `env:` field, when it is stated exactly once.
    fn one(&self, field: &str) -> Option<&str> {
        match env_values(self.event, field).as_slice() {
            [value] => Some(value),
            _ => None,
        }
    }

    fn is_of(&self, gate: &Gate) -> bool {
        self.one("project") == Some(gate.project.as_str())
            && self.one("closure") == Some(gate.closure.as_str())
    }

    /// Whether any of its slots name the candidate, or a gate and its closure.
    fn bears_on(&self, candidate: &str, gates: &[Gate]) -> bool {
        let names = |field: &str, value: &str| env_values(self.event, field).contains(&value);
        names("commit", candidate)
            || gates
                .iter()
                .any(|gate| names("project", &gate.project) && names("closure", &gate.closure))
    }

    fn is_red(&self) -> bool {
        self.one("success") != Some("true")
    }

    /// Whether this is a signed pass of exactly the derivation `gate` asks for.
    fn proves(&self, gate: &Gate, heard: &Heard<'_>) -> bool {
        self.is_of(gate) && self.proven(heard).as_ref() == Some(gate)
    }

    /// The gate and derivation this is a signed pass of, if it is one.
    fn proven(&self, heard: &Heard<'_>) -> Option<Gate> {
        let slots = &self.event.classified_as;
        let commit = self.one("commit")?;
        if self.is_red()
            || is_crossing_envelope(self.event)
            || !(self.device == heard.me || (heard.admits)(self.device))
            || one_slot(slots, MEASURE_SLOT_PREFIX).as_deref() != Some(GATE_VERDICT_MEASURE)
            || one_slot(slots, REASON_SLOT_PREFIX).as_deref() != Some("verdict")
            || ["grant", "carry"]
                .iter()
                .any(|field| !env_values(self.event, field).is_empty())
        {
            return None;
        }
        // The judge reads a record as a fold leaves it, so this device's own is shown to it the same
        // way: named as folded from here.
        let mut folded = self.event.clone();
        if folding_devices(self.event).is_empty() {
            folded
                .classified_as
                .push(format!("{VIA_SLOT}{}", self.device));
        }
        match (heard.judge)(&folded, self.device) {
            DerivationClaim::Verified(pass) if drawable(commit, &pass).is_ok() => Some(Gate {
                project: self.one("project")?.to_string(),
                closure: self.one("closure")?.to_string(),
                method: pass.method,
                input: pass.input,
            }),
            _ => None,
        }
    }

    fn answers(&self, red: &str) -> bool {
        self.one("run") == Some("fresh") && env_values(self.event, "answers").contains(&red)
    }
}

/// The gates that the passes with these names prove now, or the names that prove none. A landing that was
/// accepted here names its passes, so its gates are known without the checks that chose them.
pub(crate) fn gates_proven_by(
    records: &[(Cid, FlowRecord)],
    passes: &[&str],
    heard: &Heard<'_>,
) -> Result<Vec<Gate>, Vec<String>> {
    let mut proven: BTreeMap<&str, Gate> = BTreeMap::new();
    for (cid, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        let Some(device) = heard_from(event, heard) else {
            continue;
        };
        let verdict = Verdict { cid, event, device };
        let name = verdict.name();
        if let Some(pass) = passes.iter().find(|pass| **pass == name) {
            if let Some(gate) = verdict.proven(heard) {
                proven.insert(pass, gate);
            }
        }
    }
    let unproven: Vec<String> = passes
        .iter()
        .filter(|pass| !proven.contains_key(**pass))
        .map(ToString::to_string)
        .collect();
    if unproven.is_empty() {
        Ok(proven.into_values().collect())
    } else {
        Err(unproven)
    }
}

/// Every gate's pass, once every red heard is answered.
pub(crate) fn every_gate_passes(
    records: &[(Cid, FlowRecord)],
    candidate: &str,
    gates: &[Gate],
    heard: &Heard<'_>,
) -> Result<Vec<Proof>, NoPass> {
    let closures: Vec<&str> = gates.iter().map(|gate| gate.closure.as_str()).collect();
    let verdicts: Vec<Verdict<'_>> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Event(event) => {
                heard_from(event, heard).map(|device| Verdict { cid, event, device })
            }
            _ => None,
        })
        .filter(|verdict| verdict.bears_on(candidate, gates))
        .collect();
    let passes: Vec<(&Gate, &Verdict<'_>)> = gates
        .iter()
        .flat_map(|gate| {
            verdicts
                .iter()
                .filter(|verdict| verdict.proves(gate, heard))
                .map(move |verdict| (gate, verdict))
        })
        .collect();
    let (mut answered, mut unanswered) = (Vec::new(), Vec::new());
    for red in verdicts.iter().filter(|verdict| {
        verdict.is_red() && !is_measurement(verdict.event, &closures, verdict.device)
    }) {
        let name = red.name();
        match passes
            .iter()
            .find(|(gate, pass)| red.is_of(gate) && pass.answers(&name))
        {
            Some((gate, pass)) => answered.push((
                *gate,
                Answered {
                    red: name,
                    by: pass.name(),
                },
            )),
            None => unanswered.push(name),
        }
    }
    if !unanswered.is_empty() {
        return Err(NoPass::RedUnanswered(unanswered));
    }
    let (mut proofs, mut unproven) = (Vec::new(), Vec::new());
    for gate in gates {
        match passes.iter().find(|(of, _)| *of == gate) {
            Some((_, pass)) => {
                let answered: Vec<Answered> = answered
                    .iter()
                    .filter(|(of, _)| *of == gate)
                    .map(|(_, answered)| answered.clone())
                    .collect();
                proofs.push(Proof {
                    project: gate.project.clone(),
                    pass: answered
                        .last()
                        .map_or_else(|| pass.name(), |last| last.by.clone()),
                    answered,
                });
            }
            None => unproven.push(gate.project.clone()),
        }
    }
    if unproven.is_empty() {
        Ok(proofs)
    } else {
        Err(NoPass::Unproven(unproven))
    }
}

/// The device whose gate verdict this is: this one, or the one it was folded from. A red of a device that
/// is admitted no longer still stands, as a stop of it does; its passes prove nothing.
fn heard_from<'a>(event: &'a FlowEvent, heard: &Heard<'a>) -> Option<&'a str> {
    let is_verdict = event
        .classified_as
        .iter()
        .any(|slot| slot.strip_prefix(MEASURE_SLOT_PREFIX) == Some(GATE_VERDICT_MEASURE));
    if !is_verdict {
        return None;
    }
    match folding_devices(event).as_slice() {
        [] => Some(heard.me),
        // More than one `via:` is no fold's work. The row can prove nothing, since the judge refuses
        // it, but a red among such rows still stands, under the first device that is admitted.
        devices => devices
            .iter()
            .copied()
            .find(|&device| device == heard.me || (heard.admits)(device))
            .or_else(|| devices.first().copied()),
    }
}

#[cfg(test)]
mod tests;
