//! Producer work represented by actual draws. No projected local speed or net wall-time claim.
#[cfg(not(feature = "peer"))]
pub(super) fn summary(_: &[(cid::Cid, elohim_epr_rea::FlowRecord)]) -> serde_json::Value {
    serde_json::json!({"gateSeconds":null,"artifactReadProducerSeconds":null,"unavailable":"peer support disabled"})
}

#[cfg(feature = "peer")]
pub(super) use measured::summary;

#[cfg(feature = "peer")]
mod measured {
    use crate::flow::misses::one_slot;
    use crate::{
        artifact::{gate_use, variants},
        peer::verdict_derivation::{judge, DerivationClaim},
    };
    use cid::Cid;
    use elohim_epr_rea::{FlowEvent, FlowRecord, ReaVerb};
    use serde_json::{json, Value};
    use std::collections::{BTreeMap, BTreeSet};

    fn gate_seconds(draw: &FlowEvent, source: &FlowEvent) -> Option<f64> {
        let seconds = one_slot(source, "env:seconds=")?.parse().ok()?;
        let original = gate_use::wall_seconds(&source.quantity, seconds).ok()?;
        for (a, b) in [
            ("env:from=", "via:"),
            ("env:project=", "env:project="),
            ("env:closure=", "env:closure="),
            ("env:producedCommit=", "env:commit="),
        ] {
            if one_slot(draw, a)? != one_slot(source, b)? {
                return None;
            }
        }
        if source.resource != draw.resource || one_slot(source, "env:success=")? != "true" {
            return None;
        }
        gate_use::wall_seconds(&draw.quantity, original).ok()
    }

    pub(in crate::flow) fn summary(records: &[(Cid, FlowRecord)]) -> Value {
        let mut gates = BTreeMap::new();
        let mut uses = Vec::new();
        let mut seen = BTreeSet::new();
        for (cid, record) in records {
            let FlowRecord::Event(event) = record else {
                continue;
            };
            if event.action == ReaVerb::Use
                && !event.classified_as.iter().any(|s| s.starts_with("via:"))
                && seen.insert(*cid)
            {
                uses.push((cid, event));
            } else if event.action == ReaVerb::Produce
                && one_slot(event, "measure:") == Some("gate-verdict@1")
            {
                let Some(via) = one_slot(event, "via:") else {
                    continue;
                };
                if let DerivationClaim::Verified(proof) = judge(event, via) {
                    if one_slot(event, "env:commit=")
                        .is_some_and(|commit| gate_use::drawable(commit, &proof).is_ok())
                    {
                        gates.insert(proof.produce, event);
                    }
                }
            }
        }
        let mut gate = Vec::new();
        let mut artifact = Vec::new();
        let mut recent = Vec::new();
        let mut unmeasured = 0;
        for (cid, event) in uses.into_iter().rev() {
            let slot = |prefix: &str| one_slot(event, prefix);
            let Some(produce) = slot("env:produce=") else {
                continue;
            };
            let (kind, seconds, values) = if slot("measure:") == Some(gate_use::USE_MEASURE) {
                (
                    "gate",
                    gates.get(produce).and_then(|s| gate_seconds(event, s)),
                    &mut gate,
                )
            } else if slot("draw:") == Some("hit")
                && slot("basis:") == Some("sibling")
                && !event
                    .classified_as
                    .iter()
                    .any(|s| s.starts_with("purpose:"))
            {
                let duration = slot("requested-key:")
                    .zip(slot("variant-set:"))
                    .zip(slot("producer-key:"))
                    .and_then(|((requested, set), key)| {
                        variants::draw_duration(event, requested, set, key, produce)
                    });
                ("artifact", duration, &mut artifact)
            } else {
                continue;
            };
            if let Some(value) = seconds {
                values.push(value);
            } else {
                unmeasured += 1;
            }
            if recent.len() < 5 {
                recent.push(json!({"kind":kind,"use":cid.to_string(),"produce":produce,"seconds":seconds,"project":slot("env:project="),"from":slot("env:from="),"commit":slot("env:commit=")}));
            }
        }
        let total = |items: &[f64]| (!items.is_empty()).then(|| items.iter().sum::<f64>());
        json!({"gateSeconds":total(&gate),"artifactReadProducerSeconds":total(&artifact),"gateUses":gate.len(),"artifactReads":artifact.len(),"unmeasured":unmeasured,"recent":recent,"siblingGateOutputs":gates.len()})
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn producer_time_requires_one_real_draw_and_matching_duration() {
            let fixture: Value = serde_json::from_str(include_str!(
                "../../tests/fixtures/produce-fbac5e8a8.folded.json"
            ))
            .unwrap();
            let record: FlowRecord = serde_json::from_value(fixture["record"].clone()).unwrap();
            let FlowRecord::Event(mut draw) = record.clone() else {
                panic!("event")
            };
            let mut records = vec![(record.cid().unwrap(), record)];
            assert_eq!(summary(&records)["gateSeconds"], Value::Null);
            draw.action = ReaVerb::Use;
            draw.classified_as = vec![
                "measure:gate-use@1".into(),
                "env:produce=bafyreibixmazygouqpmcn3fkn7khrfwctcsughr55htaunuecc7j4c22ye".into(),
                format!("env:from={}", one_slot(&draw, "via:").unwrap()),
                format!("env:project={}", one_slot(&draw, "env:project=").unwrap()),
                format!("env:closure={}", one_slot(&draw, "env:closure=").unwrap()),
                format!(
                    "env:producedCommit={}",
                    one_slot(&draw, "env:commit=").unwrap()
                ),
            ];
            let used = FlowRecord::Event(draw.clone());
            records.extend(vec![(used.cid().unwrap(), used); 2]);
            let result = summary(&records);
            assert_eq!(result["gateSeconds"], 252.564);
            assert_eq!(result["artifactReadProducerSeconds"], Value::Null);
            draw.quantity = elohim_epr_rea::Magnitude::Count {
                unit: "wall-s".into(),
                value: 900.0,
            };
            let tampered = FlowRecord::Event(draw);
            records.push((tampered.cid().unwrap(), tampered));
            assert_eq!(summary(&records)["unmeasured"], 1);
            assert_eq!(summary(&records)["gateSeconds"], 252.564);
        }
    }
}
