//! Producer work represented by actual draws. No projected local speed or net wall-time claim.
#[cfg(not(feature = "peer"))]
pub(super) fn summary(
    _: &std::path::Path,
    _: &[(cid::Cid, elohim_epr_rea::FlowRecord)],
) -> serde_json::Value {
    serde_json::json!({"gateSeconds":null,"artifactReads":0,"artifactReadProducerSeconds":null,"artifactSeconds":null,"artifactInstalls":0,"unavailable":"peer support disabled"})
}

#[cfg(feature = "peer")]
pub(super) use measured::{landings, summary};

#[cfg(feature = "peer")]
mod measured {
    use crate::flow::misses::one_slot;
    use crate::{
        artifact::{gate_use, variants},
        peer::verdict_derivation::{judge, DerivationClaim},
    };
    use cid::Cid;
    use elohim_epr_rea::{FlowEvent, FlowRecord, ReaVerb};
    use eprfs_peer::{FetchedArtifact, LocalBlobContext};
    use serde_json::{json, Value};
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    #[path = "correlation.rs"]
    mod correlation;
    pub(in crate::flow) use correlation::landings;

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

    // The store checks the CID of every line. Rebuild the only valid Cite for
    // this draw, including the local recipient and the declared repository.
    fn installation(
        draw: &FlowEvent,
        used: Cid,
        local: (&str, Cid),
        receipts: &BTreeSet<Cid>,
    ) -> Option<Cid> {
        // Older reads can share a CID across attempts in the same second.
        // They remain read observations but cannot identify an installation.
        let nonce = one_slot(draw, "draw-nonce:")?;
        if nonce.len() != 32
            || !nonce
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return None;
        }
        let (device, scope) = local;
        if draw.provider.0 != device || draw.receiver != draw.provider || draw.in_scope_of != scope
        {
            return None;
        }
        let context = LocalBlobContext {
            custodian: draw.provider.clone(),
            in_scope_of: scope,
            occurred_at: draw.occurred_at.clone(),
            crossing: None,
        };
        let cite = FetchedArtifact::variant_install_cite(&context, used, draw.resource)
            .cid()
            .ok()?;
        receipts.contains(&cite).then_some(cite)
    }

    fn local_context(root: &Path) -> Option<(String, Cid)> {
        let scope = crate::flow::repository_scope(root).ok()?;
        let path = crate::device_key::resolve_path().ok()?;
        let key = crate::device_key::DeviceKey::inspect(&path).ok()?;
        Some((key.did_key(), scope))
    }

    pub(in crate::flow) fn summary(root: &Path, records: &[(Cid, FlowRecord)]) -> Value {
        let mut receipts = BTreeSet::new();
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
            } else if event.action == ReaVerb::Cite
                && seen.contains(&event.resource)
                && event
                    .classified_as
                    .first()
                    .is_some_and(|s| s == "variant-installed")
            {
                receipts.insert(*cid);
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
        let local = (!receipts.is_empty())
            .then(|| local_context(root))
            .flatten();
        let mut installed = Vec::new();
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
            let confirmed = if kind == "artifact" && seconds.is_some() {
                local.as_ref().and_then(|(device, scope)| {
                    installation(event, *cid, (device, *scope), &receipts)
                })
            } else {
                None
            };
            if let Some(value) = seconds {
                if confirmed.is_some() {
                    installed.push(value);
                }
                values.push(value);
            } else {
                unmeasured += 1;
            }
            if recent.len() < 5 {
                recent.push(json!({
                    "kind": kind,
                    "installation": confirmed.map(|c| c.to_string()),
                    "use": cid.to_string(),
                    "produce": produce,
                    "seconds": seconds,
                    "project": slot("env:project="),
                    "from": slot("env:from="),
                    "commit": slot("env:commit=")
                }));
            }
        }
        let total = |items: &[f64]| (!items.is_empty()).then(|| items.iter().sum::<f64>());
        json!({
            "gateSeconds": total(&gate),
            "artifactReadProducerSeconds": total(&artifact),
            "artifactSeconds": total(&installed),
            "artifactInstalls": installed.len(),
            "gateUses": gate.len(),
            "artifactReads": artifact.len(),
            "unmeasured": unmeasured,
            "recent": recent,
            "siblingGateOutputs": gates.len()
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn installation_requires_the_exact_local_draw_and_scope() {
            use elohim_epr_rea::{atom_cid, AgentRef, Magnitude};
            let scope = atom_cid(&"scope").unwrap();
            let context = LocalBlobContext {
                custodian: AgentRef("device".into()),
                in_scope_of: scope,
                occurred_at: "2026-12-17T00:00:00Z".into(),
                crossing: None,
            };
            let mut draw = FlowEvent {
                action: ReaVerb::Use,
                provider: context.custodian.clone(),
                receiver: context.custodian.clone(),
                in_scope_of: scope,
                resource: atom_cid(&"output").unwrap(),
                quantity: Magnitude::Count {
                    value: 16.,
                    unit: "bytes".into(),
                },
                occurred_at: context.occurred_at.clone(),
                process: None,
                fulfills: vec![],
                satisfies: vec![],
                classified_as: vec!["custody-blob".into(), format!("draw-nonce:{:032x}", 1)],
            };
            let used = FlowRecord::Event(draw.clone()).cid().unwrap();
            let cite = FetchedArtifact::variant_install_cite(&context, used, draw.resource)
                .cid()
                .unwrap();
            let local = ("device", scope);
            assert_eq!(installation(&draw, used, local, &BTreeSet::new()), None);
            let receipts = BTreeSet::from([cite]);
            assert_eq!(installation(&draw, used, local, &receipts), Some(cite));
            assert_eq!(
                installation(&draw, used, ("another", scope), &receipts),
                None
            );
            assert_eq!(installation(&draw, used, ("device", used), &receipts), None);
            assert_eq!(installation(&draw, scope, local, &receipts), None);
            let mut retry = draw.clone();
            retry.classified_as[1] = format!("draw-nonce:{:032x}", 2);
            let retry_id = FlowRecord::Event(retry.clone()).cid().unwrap();
            assert_eq!(installation(&retry, retry_id, local, &receipts), None);
            retry.classified_as.pop();
            let legacy = FlowRecord::Event(retry.clone()).cid().unwrap();
            let legacy_cite =
                FetchedArtifact::variant_install_cite(&context, legacy, retry.resource)
                    .cid()
                    .unwrap();
            assert_eq!(
                installation(&retry, legacy, local, &BTreeSet::from([legacy_cite])),
                None
            );
            draw.resource = scope;
            assert_eq!(installation(&draw, used, local, &receipts), None);
        }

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
            assert_eq!(
                summary(Path::new("."), &records)["gateSeconds"],
                Value::Null
            );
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
            let result = summary(Path::new("."), &records);
            assert_eq!(result["gateSeconds"], 252.564);
            assert_eq!(result["artifactReadProducerSeconds"], Value::Null);
            draw.quantity = elohim_epr_rea::Magnitude::Count {
                unit: "wall-s".into(),
                value: 900.0,
            };
            let tampered = FlowRecord::Event(draw);
            records.push((tampered.cid().unwrap(), tampered));
            assert_eq!(summary(Path::new("."), &records)["unmeasured"], 1);
            assert_eq!(summary(Path::new("."), &records)["gateSeconds"], 252.564);
        }
    }
}
