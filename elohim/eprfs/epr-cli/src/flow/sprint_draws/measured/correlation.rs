//! Correlation is evidence for review only. A closure hit alone never proves a landing.
use super::*;
use crate::flow::misses::{VerificationRequest, LANDING_MEASURE};

pub(in crate::flow) fn landings(
    records: &[(Cid, FlowRecord)],
    requests: &[VerificationRequest],
) -> Vec<Value> {
    let events: BTreeMap<_, _> = records
        .iter()
        .enumerate()
        .filter_map(|(i, (cid, r))| match r {
            FlowRecord::Event(e) => Some((cid.to_string(), (i, e))),
            _ => None,
        })
        .collect();
    let relevant: Vec<_> = events
        .iter()
        .filter(|(_, (_, e))| {
            matches!(
                one_slot(e, "measure:"),
                Some(LANDING_MEASURE | gate_use::USE_MEASURE)
            )
        })
        .collect();
    let local = crate::device_key::resolve_path()
        .ok()
        .and_then(|path| crate::device_key::DeviceKey::inspect(&path).ok())
        .map(|key| key.did_key());
    let now = crate::flow::arrival::now();
    let mut rows = vec![];
    for request in requests {
        let m = &request.miss;
        let Some(&(posted, _)) = events.get(&m.event) else {
            continue;
        };
        let exact = |e: &FlowEvent| {
            one_slot(e, "env:commit=") == Some(&m.commit)
                && one_slot(e, "env:project=") == Some(&m.project)
                && one_slot(e, "env:closure=") == Some(&m.closure)
        };
        let mut rejected = false;
        let mut settlement = None;
        let mut verified = None;
        for (id, (i, e)) in &relevant {
            if *i <= posted
                || one_slot(e, "via:") != m.announcer.as_deref()
                || one_slot(e, "measure:") != Some(LANDING_MEASURE)
            {
                continue;
            }
            let same = e.resource.to_string() == m.intent;
            match one_slot(e, "reason:") {
                Some("withdraw" | "dismiss") if same => rejected = true,
                Some("intent") if one_slot(e, "env:supersedes=") == Some(&m.intent) => {
                    rejected = true
                }
                Some("misses")
                    if one_slot(e, "env:change=") == Some(&m.change)
                        && (!same || one_slot(e, "env:commit=") != Some(&m.commit)) =>
                {
                    rejected = true
                }
                Some("landed") if same => {
                    if one_slot(e, "env:change=") == Some(&m.change)
                        && one_slot(e, "env:commit=") == Some(&m.commit)
                        && one_slot(e, "env:tip=") == Some(&m.commit)
                        && one_slot(e, "env:landed_as=") == Some("ff")
                    {
                        settlement = Some((*i, *id));
                    } else {
                        rejected = true
                    }
                }
                _ => {}
            }
        }
        for id in &request.verdicts {
            let Some(&(i, e)) = events.get(id) else {
                continue;
            };
            if !exact(e) {
                continue;
            }
            if one_slot(e, "env:success=") != Some("true") {
                rejected = true;
                continue;
            }
            if i <= posted || one_slot(e, "via:") == m.announcer.as_deref() {
                continue;
            }
            // On the producer, reconstruct the same channel envelope the consumer
            // verifies. Never manufacture a Use from the existence of a Produce.
            let mut folded;
            let (e, via) = if let Some(via) = one_slot(e, "via:") {
                (e, via)
            } else if let Some(device) = local.as_deref() {
                folded = e.clone();
                folded.classified_as.push(format!("via:{device}"));
                (&folded, device)
            } else {
                continue;
            };
            let DerivationClaim::Verified(proof) = judge(e, via) else {
                continue;
            };
            if gate_use::drawable(&m.commit, &proof).is_err()
                || proof
                    .result
                    .get("closure")
                    .is_some_and(|key| key != &m.closure)
                || proof
                    .result
                    .get("project")
                    .is_some_and(|project| project != &m.project)
            {
                continue;
            }
            let Some(seconds) = one_slot(e, "env:seconds=")
                .and_then(|v| v.parse().ok())
                .and_then(|value| gate_use::wall_seconds(&e.quantity, value).ok())
            else {
                continue;
            };
            let draw = relevant.iter().find_map(|(cid, (j, d))| {
                if *j <= i
                    || settlement.is_some_and(|(end, _)| *j >= end)
                    || d.action != ReaVerb::Use
                    || one_slot(d, "measure:") != Some(gate_use::USE_MEASURE)
                    || one_slot(d, "via:") != m.announcer.as_deref()
                    || !exact(d)
                    || one_slot(d, "env:produce=") != Some(&proof.produce)
                {
                    return None;
                }
                gate_seconds(d, e).map(|_| *cid)
            });
            if verified.is_none() || draw.is_some() {
                verified = Some((id, proof.produce, draw, seconds));
            }
        }
        let state = match (&verified, settlement, rejected, request.stations.is_empty()) {
            (Some((_, _, Some(_), _)), Some(_), false, false) => "verified-sibling-reuse",
            (Some(_), None, false, false) if m.wait_until.is_none_or(|until| until > now) => {
                "awaiting-landing"
            }
            _ => "missing-evidence",
        };
        let draw = verified.as_ref().and_then(|v| v.2);
        rows.push(
            json!({"state":state,"stations":request.stations,"handover":m.intent,
            "miss":m.event,"project":m.project,"commit":m.commit,"closure":m.closure,
            "verdict":verified.as_ref().map(|v|v.0),"produce":verified.as_ref().map(|v|&v.1),
            "use":draw,"producerSeconds":verified.as_ref().map(|v|v.3),
            "estimatedSavingsSeconds":null,"settlement":settlement.map(|s|s.1)}),
        );
    }
    rows
}

#[test]
fn landing_requires_the_exact_signed_chain() {
    use crate::flow::misses::{OpenMiss, StationEvidence};
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/produce-fbac5e8a8.folded.json"
    ))
    .unwrap();
    let signed: FlowRecord = serde_json::from_value(fixture["record"].clone()).unwrap();
    let FlowRecord::Event(source) = &signed else {
        panic!()
    };
    let field = |prefix| one_slot(source, prefix).unwrap().to_owned();
    let commit = field("env:commit=");
    let closure = field("env:closure=");
    let make = |slots: Vec<String>, action| {
        let mut e = source.clone();
        e.action = action;
        e.classified_as = slots;
        let r = FlowRecord::Event(e);
        (r.cid().unwrap(), r)
    };
    let landing = |kind: &str, tip: &str| {
        make(
            vec![
                format!("measure:{LANDING_MEASURE}"),
                format!("reason:{kind}"),
                format!("env:commit={commit}"),
                format!("env:tip={tip}"),
                "env:change=change".into(),
                "env:landed_as=ff".into(),
            ],
            ReaVerb::Produce,
        )
    };
    let post = landing("misses", &commit);
    let verdict = (signed.cid().unwrap(), signed.clone());
    let draw = make(
        vec![
            "measure:gate-use@1".into(),
            "env:produce=bafyreibixmazygouqpmcn3fkn7khrfwctcsughr55htaunuecc7j4c22ye".into(),
            format!("env:from={}", field("via:")),
            "env:project=orchestrator".into(),
            format!("env:commit={commit}"),
            format!("env:producedCommit={commit}"),
            format!("env:closure={closure}"),
        ],
        ReaVerb::Use,
    );
    let mut request = VerificationRequest {
        miss: OpenMiss {
            intent: source.resource.to_string(),
            event: post.0.to_string(),
            announcer: None,
            change: "change".into(),
            commit: commit.clone(),
            git_ref: "ref".into(),
            project: "orchestrator".into(),
            closure: closure.clone(),
            p90_s: None,
            wait_until: None,
            at: None,
        },
        pending: false,
        stations: vec![StationEvidence {
            commit_basis: "local",
            address: "h/a".into(),
            commitment: "claim".into(),
            fulfillment: "report".into(),
        }],
        verdicts: vec![verdict.0.to_string()],
    };
    let mut records = vec![post, verdict];
    let read = |records: &[_], r: &VerificationRequest| {
        landings(records, std::slice::from_ref(r)).remove(0)
    };
    assert_eq!(read(&records, &request)["state"], "awaiting-landing");
    request.miss.wait_until = Some(1);
    assert_eq!(read(&records, &request)["state"], "missing-evidence");
    request.miss.wait_until = None;
    records.push(landing("landed", &commit));
    assert_eq!(read(&records, &request)["state"], "missing-evidence");
    records.insert(2, draw);
    let result = read(&records, &request);
    assert_eq!(result["state"], "verified-sibling-reuse");
    assert_eq!(result["producerSeconds"], 252.564);
    assert!(result["estimatedSavingsSeconds"].is_null());
    request.miss.closure = "other".into();
    assert_eq!(read(&records, &request)["state"], "missing-evidence");
    request.miss.closure = closure.clone();
    records[3] = landing("landed", "other");
    assert_eq!(read(&records, &request)["state"], "missing-evidence");
    records[3] = landing("landed", &commit);
    let red = make(
        vec![
            format!("env:commit={commit}"),
            "env:project=orchestrator".into(),
            format!("env:closure={closure}"),
            "env:success=false".into(),
        ],
        ReaVerb::Produce,
    );
    request.verdicts.push(red.0.to_string());
    records.push(red);
    assert_eq!(read(&records, &request)["state"], "missing-evidence");
    records.pop();
    records.push(landing("withdraw", &commit));
    assert_eq!(read(&records, &request)["state"], "missing-evidence");
}
