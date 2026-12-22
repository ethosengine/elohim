use super::*;
use elohim_epr_rea::{
    atom_cid, AgentRef, Commitment, CommitmentState, FlowStore, Intent, MemoryFlowStore,
    ResourceSpec,
};

#[test]
fn the_landed_fulfilment_and_its_explicit_draw_reproduce_in_any_store_order() {
    let scope = atom_cid(&"scope").unwrap();
    let output = atom_cid(&"output").unwrap();
    let party = AgentRef("human:fixture".into());
    let spec = ResourceSpec {
        classified_as: vec!["fixture".into()],
        quantity: None,
    };
    let mut store = MemoryFlowStore::new();
    let intent = store
        .append(FlowRecord::Intent(Intent {
            action: ReaVerb::Produce,
            resource_spec: spec.clone(),
            in_scope_of: scope,
            raised_by: party.clone(),
        }))
        .unwrap();
    let commitment = store
        .append(FlowRecord::Commitment(Commitment {
            action: ReaVerb::Produce,
            provider: party.clone(),
            receiver: party.clone(),
            resource_spec: spec,
            in_scope_of: scope,
            valid_from: None,
            valid_until: None,
            state: CommitmentState::Active,
            satisfies: vec![intent],
            bound: None,
        }))
        .unwrap();
    let event = FlowEvent {
        action: ReaVerb::Produce,
        provider: party.clone(),
        receiver: party,
        resource: output,
        process: None,
        in_scope_of: scope,
        fulfills: vec![commitment],
        satisfies: Vec::new(),
        occurred_at: "2026-12-12T00:00:00Z".into(),
        quantity: Magnitude::Count {
            value: 2.5,
            unit: "wall-s".into(),
        },
        classified_as: vec!["report:DONE_WITH_CONCERNS".into(), "commit:abcd123".into()],
    };
    let produce = store.append(FlowRecord::Event(event.clone())).unwrap();
    let mut draw = event.clone();
    draw.action = ReaVerb::Use;
    draw.fulfills.clear();
    draw.classified_as = vec![format!("env:produce={produce}")];
    let used = store.append(FlowRecord::Event(draw.clone())).unwrap();
    draw.resource = scope;
    store.append(FlowRecord::Event(draw)).unwrap();
    let mut unplaced = event.clone();
    unplaced.classified_as.clear();
    let unplaced = store.append(FlowRecord::Event(unplaced)).unwrap();
    let mut outside = event.clone();
    outside.classified_as = vec!["commit:bbbbbbb".into()];
    store.append(FlowRecord::Event(outside)).unwrap();
    let other_event = event.clone();
    let mut unrelated = event;
    unrelated.fulfills = vec![scope];
    store.append(FlowRecord::Event(unrelated)).unwrap();

    // A second promise, delivered in the same range.
    let mut other_spec = ResourceSpec {
        classified_as: vec!["other".into()],
        quantity: None,
    };
    let other_intent = store
        .append(FlowRecord::Intent(Intent {
            action: ReaVerb::Produce,
            resource_spec: other_spec.clone(),
            in_scope_of: scope,
            raised_by: AgentRef("human:fixture".into()),
        }))
        .unwrap();
    other_spec.classified_as.push("claimed".into());
    let other_commitment = store
        .append(FlowRecord::Commitment(Commitment {
            action: ReaVerb::Produce,
            provider: AgentRef("human:fixture".into()),
            receiver: AgentRef("human:fixture".into()),
            resource_spec: other_spec,
            in_scope_of: scope,
            valid_from: None,
            valid_until: None,
            state: CommitmentState::Active,
            satisfies: vec![other_intent],
            bound: None,
        }))
        .unwrap();
    let mut other = other_event;
    other.fulfills = vec![other_commitment];
    let other = store.append(FlowRecord::Event(other)).unwrap();

    let render = |records: &[(Cid, FlowRecord)], intent: Option<Cid>| {
        let report = project(
            records,
            intent,
            "base".into(),
            "tip".into(),
            |name| match name {
                "abcd123" => Placement::Within("landed".into()),
                "bbbbbbb" => Placement::Outside,
                _ => panic!("unexpected commit {name}"),
            },
        )
        .unwrap();
        serde_json::to_value(report).unwrap()
    };
    let mut records = store.records().unwrap();
    let report = render(&records, Some(intent));
    let all = render(&records, None);
    records.reverse();
    assert_eq!(report, render(&records, Some(intent)));
    assert_eq!(all, render(&records, None));
    let entries = report["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["fulfilment"], produce.to_string());
    assert_eq!(entries[0]["satisfies"], serde_json::json!([["fixture"]]));
    assert_eq!(entries[0]["status"], "DONE_WITH_CONCERNS");
    assert_eq!(entries[0]["commitsInRange"], serde_json::json!(["landed"]));
    assert_eq!(entries[0]["resource"], output.to_string());
    assert_eq!(entries[0]["linkedUses"].as_array().unwrap().len(), 1);
    assert_eq!(entries[0]["linkedUses"][0]["event"], used.to_string());
    assert_eq!(
        report["unplacedFulfilments"],
        serde_json::json!([unplaced.to_string()])
    );

    // The whole range holds both promises, names each, and claims no single intent. The event that
    // fulfils no commitment stays out.
    assert!(all.get("intent").is_none() && all.get("classification").is_none());
    let mut delivered: Vec<_> = all["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["fulfilment"].clone(), e["satisfies"].clone()))
        .collect();
    delivered.sort_by_key(|(_, satisfies)| satisfies.to_string());
    assert_eq!(
        delivered,
        [
            (produce.to_string().into(), serde_json::json!([["fixture"]])),
            (other.to_string().into(), serde_json::json!([["other"]])),
        ]
    );
    assert_eq!(all["unplacedFulfilments"], report["unplacedFulfilments"]);
}
