//! Local station notes. Both readers use the same closure index and join on the intent
//! and all commitments that satisfy it. A matching display label alone is never evidence.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use cid::Cid;
use elohim_epr_rea::FlowRecord;
use serde::Serialize;

use super::{OpenFinding, DISPOSITION_PLACEHOLDER};
use crate::flow::{closures, memory, read, shell_quote};

pub(in crate::flow) struct StationNotes {
    commitments: BTreeMap<String, BTreeSet<String>>,
    open: Vec<(&'static str, closures::CorrectionRecord)>,
    rulings: Vec<(String, Ruling)>,
}

#[derive(Serialize)]
struct Ruling {
    cid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::flow) struct Why<'a> {
    open_finding_count: usize,
    open_findings: Vec<&'a str>,
    ruling_count: usize,
    rulings: Vec<&'a Ruling>,
}

impl Why<'_> {
    pub(in crate::flow) fn line(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.open_findings.is_empty() {
            parts.push(format!(
                "open findings ({}) {}",
                self.open_finding_count,
                self.open_findings.join(", ")
            ));
        }
        if !self.rulings.is_empty() {
            let labels: Vec<_> = self
                .rulings
                .iter()
                .map(|r| match &r.reason {
                    Some(reason) => format!("{} — {reason}", r.cid),
                    None => format!("{} (address only)", r.cid),
                })
                .collect();
            parts.push(format!(
                "rulings ({}) {}",
                self.ruling_count,
                labels.join(", ")
            ));
        }
        (!parts.is_empty()).then(|| format!("why · {}", parts.join(" · ")))
    }
}

impl StationNotes {
    pub(in crate::flow) fn new(root: &Path, records: &[(Cid, FlowRecord)]) -> Self {
        let mut stewards = BTreeMap::new();
        Self::build(records, |actor| {
            *stewards
                .entry(actor.to_owned())
                .or_insert_with(|| matches!(memory::person_steward_refusal(root, actor), Ok(None)))
        })
    }

    fn build(records: &[(Cid, FlowRecord)], mut is_steward: impl FnMut(&str) -> bool) -> Self {
        let mut commitments: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut rulings = Vec::new();
        let mut seen = BTreeSet::new();
        for (cid, record) in records {
            match record {
                FlowRecord::Commitment(c) => {
                    for intent in &c.satisfies {
                        commitments
                            .entry(intent.to_string())
                            .or_default()
                            .insert(cid.to_string());
                    }
                }
                FlowRecord::Event(e)
                    if e.classified_as.first().map(String::as_str) == Some("run:ruling")
                        && read::is_note(e)
                        && seen.insert(*cid) =>
                {
                    let view = read::note_view(cid, e);
                    // As for policy rulings, a steward named beside an agent does not
                    // make the agent's words the steward's.
                    let authored = view.steward.as_deref() == Some(view.actor.as_str())
                        && is_steward(&view.actor);
                    rulings.push((
                        e.resource.to_string(),
                        Ruling {
                            cid: view.cid,
                            reason: view.reason.filter(|_| authored),
                        },
                    ));
                }
                _ => {}
            }
        }
        let index = closures::index(records);
        let mut open: Vec<_> = index
            .open()
            .cloned()
            .map(|row| ("run:correction", row))
            .chain(
                index
                    .open_observations()
                    .cloned()
                    .map(|row| ("run:observation", row)),
            )
            .collect();
        open.sort_by_key(|(_, row)| row.index);
        Self {
            commitments,
            open,
            rulings,
        }
    }

    fn on_station(&self, intent: &str, resource: &str) -> bool {
        resource == intent
            || self
                .commitments
                .get(intent)
                .is_some_and(|cs| cs.contains(resource))
    }

    fn findings(&self, intent: &str) -> Vec<(&'static str, &closures::CorrectionRecord)> {
        self.open
            .iter()
            .filter(|(_, row)| self.on_station(intent, &row.resource))
            .map(|(kind, row)| (*kind, row))
            .collect()
    }

    pub(super) fn open_findings(&self, intent: &str) -> Vec<OpenFinding> {
        self.findings(intent)
            .into_iter()
            .map(|(kind, row)| OpenFinding {
                cid: row.cid.clone(),
                kind: kind.to_string(),
                subject: row.target.clone(),
                reason: row.reason.clone(),
                close: format!(
                    "epr flow note --on {} --kind observation --closes {} --reason {}",
                    shell_quote(&row.target),
                    shell_quote(&row.cid),
                    shell_quote(DISPOSITION_PLACEHOLDER)
                ),
            })
            .collect()
    }

    pub(in crate::flow) fn why(&self, intent: &str) -> Why<'_> {
        let open_findings: Vec<_> = self
            .findings(intent)
            .into_iter()
            .map(|(_, f)| f.cid.as_str())
            .collect();
        let rulings: Vec<_> = self
            .rulings
            .iter()
            .filter(|(resource, _)| self.on_station(intent, resource))
            .map(|(_, ruling)| ruling)
            .collect();
        Why {
            open_finding_count: open_findings.len(),
            open_findings,
            ruling_count: rulings.len(),
            rulings,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::note::NOTE_UNIT;
    use elohim_epr_rea::{atom_cid, AgentRef, FlowEvent, Magnitude, ReaVerb};

    #[test]
    fn only_a_resolved_person_stewards_own_ruling_supplies_words() {
        let intent = atom_cid(&"intent").unwrap();
        let ruling = |actor: &str, steward: &str, reason: &str| {
            let event = FlowEvent {
                action: ReaVerb::Cite,
                provider: AgentRef(actor.into()),
                receiver: AgentRef("repo:fixture/test".into()),
                resource: intent,
                quantity: Magnitude::Count {
                    value: 1.0,
                    unit: NOTE_UNIT.into(),
                },
                process: None,
                in_scope_of: intent,
                fulfills: vec![],
                satisfies: vec![],
                classified_as: vec![
                    "run:ruling".into(),
                    "h/A".into(),
                    format!("reason:{reason}"),
                    format!("steward:{steward}"),
                ],
                occurred_at: "2026-12-20T00:00:00Z".into(),
            };
            (atom_cid(&event).unwrap(), FlowRecord::Event(event))
        };
        let records = [
            ruling("human:ada", "human:ada", "Keep the original."),
            ruling("agent:writer@test", "human:ada", "Agent's words"),
            ruling("human:unresolved", "human:unresolved", "Unresolved words"),
        ];
        let notes = StationNotes::build(&records, |actor| actor == "human:ada");
        let why = notes.why(&intent.to_string());
        assert_eq!(why.ruling_count, 3);
        let line = why.line().unwrap();
        let json = serde_json::to_string(&why).unwrap();
        for output in [line, json] {
            assert!(output.contains("Keep the original."));
            assert!(!output.contains("Agent's words"));
            assert!(!output.contains("Unresolved words"));
            for (cid, _) in &records {
                assert!(output.contains(&cid.to_string()));
            }
        }
        assert!(notes.why("another intent").line().is_none());
    }
}
