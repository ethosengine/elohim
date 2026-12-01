//! Deterministic dependency-group selection; this projection grants no deletion authority.
use super::*;
use crate::feedback_capacity::Capacity;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub reclaimable_bytes: u64,
    pub protected_bytes: u64,
    pub selected_bytes: u64,
    pub waiting: Vec<String>,
    pub selected: BTreeSet<usize>,
}

pub(super) fn references(value: &serde_json::Value, out: &mut BTreeSet<Cid>) {
    if let Some(s) = value.as_str() {
        if let Ok(cid) = s.parse() {
            out.insert(cid);
        }
    }
    // Only an array is asked whether it is an address: from a JSON value the address type
    // deserialises only from a sequence of bytes, so asking a string, a number or an object
    // could only build an error. The tests assert that refusal at every other node.
    if value.is_array() {
        if let Ok(cid) = Cid::deserialize(value) {
            out.insert(cid);
        }
    }
    match value {
        serde_json::Value::Array(a) => {
            for v in a {
                references(v, out);
            }
        }
        serde_json::Value::Object(o) => {
            for v in o.values() {
                references(v, out);
            }
        }
        _ => {}
    }
}

fn time(s: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.to_utc())
        .filter(|t| *t <= now)
}

pub(super) enum FlowKnowledge<'a> {
    Known(&'a BTreeSet<Cid>),
    Unconsulted,
}

pub(super) fn select(
    entries: &[Entry],
    lines: &[&str],
    capacity: &Capacity,
    flow: FlowKnowledge<'_>,
    now: DateTime<Utc>,
    incoming: &BTreeSet<Cid>,
    reserved_bytes: u64,
) -> Result<Selection> {
    let empty = BTreeSet::new();
    let flow_refs = match &flow {
        FlowKnowledge::Known(refs) => *refs,
        FlowKnowledge::Unconsulted => &empty,
    };
    let index: BTreeMap<_, _> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.cid, i))
        .collect();
    let mut parent: Vec<usize> = (0..entries.len()).collect();
    fn root(parent: &[usize], mut i: usize) -> usize {
        while parent[i] != i {
            i = parent[i];
        }
        i
    }
    let mut unknown = BTreeSet::new();
    for (i, e) in entries.iter().enumerate() {
        let mut refs = BTreeSet::new();
        references(
            &serde_json::to_value(&e.record).map_err(|e| FabricError::Encode(e.to_string()))?,
            &mut refs,
        );
        for cid in refs {
            if let Some(j) = index.get(&cid) {
                let a = root(&parent, i);
                let b = root(&parent, *j);
                parent[a] = b;
            } else if !flow_refs.contains(&cid) {
                unknown.insert(i);
            }
        }
    }
    // Without flow knowledge, waive every unknown dependency before protecting groups.
    // The empty flow-reference set above also grants no entry protection. Comparing
    // modes requires the same entries, lines, capacity, incoming set, reservation and `now`.
    if matches!(flow, FlowKnowledge::Unconsulted) {
        unknown.clear();
    }
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for i in 0..entries.len() {
        groups.entry(root(&parent, i)).or_default().push(i);
    }
    let mut eligible = vec![];
    let mut result = Selection {
        reclaimable_bytes: 0,
        protected_bytes: 0,
        selected_bytes: 0,
        waiting: vec![],
        selected: BTreeSet::new(),
    };
    for group in groups.values() {
        let bytes: u64 = group.iter().map(|i| lines[*i].len() as u64).sum();
        let mut protected = group.iter().any(|i| {
            entries[*i].protected == Some(true)
                || unknown.contains(i)
                || flow_refs.contains(&entries[*i].cid)
                || incoming.contains(&entries[*i].cid)
        });
        let mut newest = None;
        let classified: BTreeSet<Cid> = group
            .iter()
            .filter_map(|i| match &entries[*i].record {
                Feedback::EvidenceLink {
                    occurrence,
                    relation: Relation::RoutineSuccess,
                    ..
                } => Some(*occurrence),
                _ => None,
            })
            .collect();
        let mut routine = true;
        let mut recovery = BTreeMap::new();
        for i in group {
            let e = &entries[*i];
            match &e.record {
                Feedback::Occurrence(o) => {
                    let mut dependencies = BTreeSet::new();
                    references(
                        &serde_json::to_value(&e.record)
                            .map_err(|e| FabricError::Encode(e.to_string()))?,
                        &mut dependencies,
                    );
                    routine &= (e.automatic == Some(true) || classified.contains(&e.cid))
                        && o.outcome == Outcome::Passed
                        && o.source.producer != "human"
                        && o.message.is_none()
                        && dependencies.is_empty();
                    let t = time(&o.observed_at, now);
                    protected |= t.is_none();
                    newest = newest.max(t);
                }
                Feedback::EvidenceLink {
                    relation: Relation::Protected,
                    ..
                } => {
                    protected = true;
                    routine = false;
                }
                Feedback::EvidenceLink {
                    relation: Relation::RoutineSuccess,
                    at,
                    ..
                } => {
                    protected |= time(at, now).is_none();
                }
                Feedback::EvidenceLink {
                    occurrence,
                    evidence,
                    relation: Relation::ExperiencedRecovery,
                    at,
                    ..
                } => {
                    routine = false;
                    let t = time(at, now);
                    protected |= t.is_none();
                    newest = newest.max(t);
                    if let Some(t) = t {
                        recovery.insert(*occurrence, t);
                        recovery.insert(*evidence, t);
                    }
                }
                Feedback::EvidenceLink { at, .. } | Feedback::Interpretation { at, .. } => {
                    routine = false;
                    let t = time(at, now);
                    protected |= t.is_none();
                    newest = newest.max(t);
                }
                Feedback::CommitmentLink { .. } => {
                    routine = false;
                    protected = true;
                }
            }
        }
        let resolved = !recovery.is_empty()
            && group.iter().all(|i| match &entries[*i].record {
                Feedback::Occurrence(_) => recovery.contains_key(&entries[*i].cid),
                _ => true,
            });
        let age = newest.map(|t| (now - t).num_seconds());
        let days = if routine {
            capacity.parameters.routine_days
        } else {
            capacity.parameters.resolved_days
        };
        let old = age.is_some_and(|s| s >= i64::from(days) * 86400);
        if !protected && (routine || resolved) && old {
            result.reclaimable_bytes += bytes;
            let cid = group
                .iter()
                .map(|i| entries[*i].cid.to_string())
                .min()
                .unwrap_or_default();
            eligible.push((newest, cid, group, bytes));
        } else {
            result.protected_bytes += bytes;
            if unknown.iter().any(|i| group.contains(i)) {
                result
                    .waiting
                    .push("unavailable reference information".into());
            }
            if !routine && !resolved {
                result.waiting.push("experience needs classification or experienced recovery; legacy format is not a retention exemption".into());
            }
            if !old {
                result.waiting.push(
                    "minimum age not established (young, unknown or future timestamp)".into(),
                );
            }
            if protected {
                result
                    .waiting
                    .push("protected evidence, retained reference, or unknown dependency".into());
            }
        }
    }
    eligible.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let total: u64 = lines.iter().map(|s| s.len() as u64).sum();
    for (_, _, group, bytes) in eligible {
        if total.saturating_sub(result.selected_bytes)
            <= capacity.target().saturating_sub(reserved_bytes)
        {
            break;
        }
        result.selected.extend(group.iter().copied());
        result.selected_bytes += bytes;
    }
    result.waiting.sort();
    result.waiting.dedup();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{BTreeSet, Cid};
    use crate::feedback::{Entry, Feedback, Occurrence, Outcome, Relation, Source};
    use crate::model::{
        AgentRef, Bound, Commitment, CommitmentState, DepEdge, EdgeSpec, EdgeStatus, Governor,
        Intent, PinnedRef, Process, ProcessSpec, ResourceSpec, StageSpec, ValidatorRef,
    };
    use crate::{atom_cid, FlowEvent, FlowRecord, Magnitude, ReaVerb};
    use serde_json::{json, Value};

    // Preserve the old body verbatim, including its recursive calls: this alias keeps
    // those calls in the cloning oracle rather than dispatching to production.
    use self::references_by_cloning as references;

    fn references_by_cloning(value: &serde_json::Value, out: &mut BTreeSet<Cid>) {
        if let Some(s) = value.as_str() {
            if let Ok(cid) = s.parse() {
                out.insert(cid);
            }
        }
        if let Ok(cid) = serde_json::from_value::<Cid>(value.clone()) {
            out.insert(cid);
        }
        match value {
            serde_json::Value::Array(a) => {
                for v in a {
                    references(v, out);
                }
            }
            serde_json::Value::Object(o) => {
                for v in o.values() {
                    references(v, out);
                }
            }
            _ => {}
        }
    }

    /// The two deserialisers must agree at every node, not only in the set they leave: a
    /// set hides an address one of them accepts where the string parse already found it.
    /// This compares the two library calls, not production, using the versions pinned by the workspace compiling these tests.
    fn assert_same_acceptance(label: &str, value: &Value) {
        use serde::Deserialize as _;
        let owned = serde_json::from_value::<Cid>(value.clone()).ok();
        let borrowed = Cid::deserialize(value).ok();
        assert_eq!(owned, borrowed, "{label}: owned versus borrowed at a node");
        // The premise of production's guard: nothing but an array is ever an address here.
        assert!(
            value.is_array() || owned.is_none(),
            "{label}: the cloning call accepted a node that is not an array"
        );
        match value {
            Value::Array(values) => {
                for inner in values {
                    assert_same_acceptance(label, inner);
                }
            }
            Value::Object(values) => {
                for inner in values.values() {
                    assert_same_acceptance(label, inner);
                }
            }
            _ => {}
        }
    }

    fn assert_references(label: &str, value: &Value, expected: &[Cid]) {
        assert_same_acceptance(label, value);
        let mut old = BTreeSet::new();
        let mut new = BTreeSet::new();
        references_by_cloning(value, &mut old);
        super::references(value, &mut new);
        assert_eq!(old, new, "{label}: old versus borrowed");
        assert_eq!(new, expected.iter().copied().collect(), "{label}: expected");
    }

    #[test]
    fn references_cover_every_feedback_variant_and_relation() {
        let a = atom_cid(&"occurrence").unwrap();
        let b = atom_cid(&"evidence").unwrap();
        let mut records = vec![
            Feedback::Occurrence(Occurrence {
                source: Source {
                    producer: "brit".into(),
                    run: "reference-test".into(),
                    item: "status".into(),
                },
                observed_at: "2020-01-01T00:00:00Z".into(),
                participant: None,
                subject: "status".into(),
                outcome: Outcome::Passed,
                count: 1,
                duration_ms: None,
                impact: None,
                message: None,
                detail: json!({"string": a.to_string(), "bytes": b}),
            }),
            Feedback::Interpretation {
                occurrences: vec![a, b],
                author: "alice".into(),
                at: "2020-01-02T00:00:00Z".into(),
                summary: "interpretation".into(),
                objective: None,
            },
            Feedback::CommitmentLink {
                occurrence: a,
                commitment: b,
            },
        ];
        for relation in [
            Relation::Attempt,
            Relation::Workaround,
            Relation::VerifiedFix,
            Relation::AvailableRelease,
            Relation::ExperiencedRecovery,
            Relation::RoutineSuccess,
            Relation::Protected,
        ] {
            records.push(Feedback::EvidenceLink {
                occurrence: a,
                evidence: b,
                relation,
                observer: "alice".into(),
                at: "2020-01-02T00:00:00Z".into(),
                outcome: Outcome::Passed,
            });
        }
        for record in records {
            assert_references(
                &format!("{record:?}"),
                &serde_json::to_value(&record).unwrap(),
                &[a, b],
            );
        }
    }

    #[test]
    fn references_cover_every_flow_record_variant() {
        // Even identity/timestamp/unit strings can contain addresses at this typed
        // serialization boundary; this tests extraction, not their domain semantics.
        for classification in [false, true] {
            let a: [Cid; 42] = std::array::from_fn(|i| {
                atom_cid(&format!("flow-field-{classification}-{i}")).unwrap()
            });
            assert_eq!(a.iter().copied().collect::<BTreeSet<_>>().len(), a.len());
            let quantity = |address: Cid| {
                if classification {
                    Magnitude::Classification { frame_ref: address }
                } else {
                    Magnitude::Count {
                        value: 1.0,
                        unit: address.to_string(),
                    }
                }
            };
            let records = [
                (
                    "Intent",
                    FlowRecord::Intent(Intent {
                        action: ReaVerb::Use,
                        resource_spec: ResourceSpec {
                            classified_as: vec![a[0].to_string()],
                            quantity: Some(quantity(a[1])),
                        },
                        in_scope_of: a[2],
                        raised_by: AgentRef(a[3].to_string()),
                    }),
                    vec![a[0], a[1], a[2], a[3]],
                ),
                (
                    "Commitment",
                    FlowRecord::Commitment(Commitment {
                        action: ReaVerb::Use,
                        provider: AgentRef(a[4].to_string()),
                        receiver: AgentRef(a[5].to_string()),
                        resource_spec: ResourceSpec {
                            classified_as: vec![a[6].to_string()],
                            quantity: Some(quantity(a[7])),
                        },
                        in_scope_of: a[8],
                        valid_from: Some(a[9].to_string()),
                        valid_until: Some(a[10].to_string()),
                        state: CommitmentState::Active,
                        satisfies: vec![a[11]],
                        bound: Some(Bound::new(100.0, a[12].to_string(), 85.0).unwrap()),
                    }),
                    vec![a[4], a[5], a[6], a[7], a[8], a[9], a[10], a[11], a[12]],
                ),
                (
                    "Event",
                    FlowRecord::Event(FlowEvent {
                        action: ReaVerb::Use,
                        provider: AgentRef(a[13].to_string()),
                        receiver: AgentRef(a[14].to_string()),
                        resource: a[15],
                        quantity: quantity(a[16]),
                        process: Some(a[17]),
                        in_scope_of: a[18],
                        fulfills: vec![a[19]],
                        satisfies: vec![a[20]],
                        occurred_at: a[21].to_string(),
                        classified_as: vec![a[22].to_string()],
                    }),
                    vec![
                        a[13], a[14], a[15], a[16], a[17], a[18], a[19], a[20], a[21], a[22],
                    ],
                ),
                (
                    "Process",
                    FlowRecord::Process(Process {
                        spec: PinnedRef {
                            id: a[23].to_string(),
                            version: 1,
                        },
                        in_scope_of: a[24],
                        inputs: vec![a[25]],
                        outputs: vec![a[26]],
                        classified_as: vec![a[27].to_string()],
                    }),
                    vec![a[23], a[24], a[25], a[26], a[27]],
                ),
                (
                    "Spec",
                    FlowRecord::Spec(ProcessSpec {
                        id: a[28].to_string(),
                        version: 1,
                        stages: vec![StageSpec {
                            name: a[29].to_string(),
                            artifact_kind: a[30].to_string(),
                        }],
                        edges: vec![EdgeSpec {
                            from: a[31].to_string(),
                            to: a[32].to_string(),
                            validators: vec![ValidatorRef {
                                id: a[33].to_string(),
                            }],
                            meaningful: true,
                        }],
                    }),
                    vec![a[28], a[29], a[30], a[31], a[32], a[33]],
                ),
                (
                    "Edge held",
                    FlowRecord::Edge(
                        DepEdge::new(
                            a[34].to_string(),
                            a[35].to_string(),
                            Some(a[36].to_string()),
                            Governor::CiteSeal,
                            Some(a[37]),
                            AgentRef(a[38].to_string()),
                            0,
                            Some(EdgeStatus::Held {
                                reason: a[39].to_string(),
                                valid_from: 0,
                                superseded_by: Some(a[40]),
                            }),
                        )
                        .unwrap()
                        .with_to_resource(a[41]),
                    ),
                    vec![a[34], a[35], a[36], a[37], a[38], a[39], a[40], a[41]],
                ),
            ];
            for (label, record, expected) in records {
                assert_references(
                    &format!("{label}, classification={classification}"),
                    &serde_json::to_value(&record).unwrap(),
                    &expected,
                );
            }
        }
        // Non-CiteSeal governors cannot legally coexist with sealed_cid.
        let a: [Cid; 4] = std::array::from_fn(|i| atom_cid(&format!("governor-{i}")).unwrap());
        for (governor, expected) in [
            (Governor::Compiler(a[0].to_string()), a[0]),
            (Governor::Codegen(a[1].to_string()), a[1]),
            (Governor::SchemaContract(a[2].to_string()), a[2]),
            (Governor::Test(a[3].to_string()), a[3]),
        ] {
            let record = FlowRecord::Edge(
                DepEdge::new(
                    "from".into(),
                    "to".into(),
                    None,
                    governor,
                    None,
                    AgentRef("agent".into()),
                    0,
                    None,
                )
                .unwrap(),
            );
            assert_references(
                &format!("{record:?}"),
                &serde_json::to_value(&record).unwrap(),
                &[expected],
            );
        }
    }

    #[test]
    fn references_cover_json_shapes_and_deduplicate() {
        let a = atom_cid(&"address").unwrap();
        let b = atom_cid(&"other-address").unwrap();
        use multihash_codetable::{Code, MultihashDigest};
        let wide = Cid::new_v1(0x71, Code::Sha2_512.digest(b"wide-address"));
        let v0 = Cid::new_v0(Code::Sha2_256.digest(b"v0-address")).unwrap();
        assert_eq!(wide.to_bytes().len(), 68);
        assert_eq!(v0.to_bytes().len(), 34);
        assert!(v0.to_string().starts_with("Qm"));
        // Cid aliases CidGeneric<64>: encode a valid larger multihash using
        // the same API, then require both walkers to reject its 65-byte digest.
        let oversized = cid::CidGeneric::<65>::new_v1(
            0x71,
            cid::multihash::Multihash::<65>::wrap(0x13, &[7; 65]).unwrap(),
        );
        let mut trailing = a.to_bytes();
        trailing.extend([0, 255]);
        for (label, value, expected) in [
            ("sha2-512 string", json!(wide.to_string()), vec![wide]),
            ("sha2-512 bytes", json!(wide.to_bytes()), vec![wide]),
            ("CIDv0 string", json!(v0.to_string()), vec![v0]),
            ("CIDv0 bytes", json!(v0.to_bytes()), vec![v0]),
            (
                "oversized digest bytes",
                json!(oversized.to_bytes()),
                vec![],
            ),
            ("string", json!(a.to_string()), vec![a]),
            ("bytes", json!(a.to_bytes()), vec![a]),
            (
                "trailing bytes accepted by Cid::read_bytes",
                json!(trailing),
                vec![a],
            ),
            ("non-address integers", json!([1, 2, 3]), vec![]),
            ("non-integer", json!(["byte"]), vec![]),
            ("negative", json!([-1]), vec![]),
            ("over 255", json!([256]), vec![]),
            ("float", json!([1.0]), vec![]),
            (
                "mixed invalid elements",
                json!(["byte", -1, 256, 1.5]),
                vec![],
            ),
            (
                "nested bytes",
                json!([[a.to_bytes()], [b.to_bytes()]]),
                vec![a, b],
            ),
            (
                "slash object traversed",
                json!({"/": a.to_string()}),
                vec![a],
            ),
            ("invalid address string", json!("bafy!not-a-cid"), vec![]),
            ("empty array", json!([]), vec![]),
            ("empty object", json!({}), vec![]),
            ("null", json!(null), vec![]),
            ("true", json!(true), vec![]),
            ("false", json!(false), vec![]),
            ("integer", json!(42), vec![]),
            ("negative scalar", json!(-1), vec![]),
            ("float scalar", json!(1.5), vec![]),
            (
                "same address twice",
                json!([a.to_string(), a.to_bytes()]),
                vec![a],
            ),
        ] {
            assert_references(label, &value, &expected);
        }
        // Valid CID prefixes must not hide invalid elements later in the array:
        // the CID visitor consumes the entire u8 sequence before parsing its bytes.
        for invalid in [json!("byte"), json!(-1), json!(256), json!(1.0)] {
            let mut bytes = serde_json::to_value(a.to_bytes()).unwrap();
            bytes.as_array_mut().unwrap().push(invalid);
            assert_references("invalid element after valid prefix", &bytes, &[]);
        }
    }

    #[test]
    fn references_walk_four_hundred_alternating_containers() {
        std::thread::Builder::new()
            .stack_size(32 * 1024 * 1024)
            .spawn(|| {
                let address = atom_cid(&"deep-address").unwrap();
                let mut value = json!(address.to_bytes());
                for depth in 0..400 {
                    value = if depth % 2 == 0 {
                        json!({"child": value})
                    } else {
                        json!([value])
                    };
                }
                assert_references("depth 400", &value, &[address]);
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn references_cover_every_committed_feedback_and_flow_fixture_line() {
        // These fixtures' address-bearing fields were inspected explicitly. Expected
        // sets come from those typed fields, not either recursive extraction routine.
        // Only fixtures this crate's src already reads are used: a new fixture read from a
        // test module in src would re-key every gate that builds the crate.
        // The interrupted forms are read through the directory generation.rs's tests already
        // walk, so this adds no read of its own.
        let interrupted = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/feedback-interrupted");
        let read = |name: &str| {
            std::fs::read_to_string(interrupted.join(name))
                .unwrap_or_else(|error| panic!("{name}: {error}"))
        };
        let fixtures = [
            (
                "depedge-before-to-resource.flows.jsonl",
                2,
                include_str!("../../tests/fixtures/depedge-before-to-resource.flows.jsonl")
                    .to_owned(),
            ),
            (
                "feedback-interrupted/form-0001/activate/generation-0.jsonl",
                4,
                read("form-0001/activate/generation-0.jsonl"),
            ),
            (
                "feedback-interrupted/form-0001/activate/generation-1.jsonl",
                3,
                read("form-0001/activate/generation-1.jsonl"),
            ),
            (
                "feedback-interrupted/form-0001/checkpoint/generation-0.jsonl",
                4,
                read("form-0001/checkpoint/generation-0.jsonl"),
            ),
            (
                "feedback-interrupted/form-0001/checkpoint/generation-1.jsonl",
                3,
                read("form-0001/checkpoint/generation-1.jsonl"),
            ),
            (
                "feedback-interrupted/form-0001/directory/generation-0.jsonl",
                4,
                read("form-0001/directory/generation-0.jsonl"),
            ),
            (
                "feedback-interrupted/form-0001/directory/generation-1.jsonl",
                3,
                read("form-0001/directory/generation-1.jsonl"),
            ),
            (
                "feedback-interrupted/form-0001/generation/generation-0.jsonl",
                4,
                read("form-0001/generation/generation-0.jsonl"),
            ),
            (
                "feedback-interrupted/form-0001/generation/generation-1.jsonl",
                3,
                read("form-0001/generation/generation-1.jsonl"),
            ),
            (
                "feedback-interrupted/form-0001/journal/generation-1.jsonl",
                3,
                read("form-0001/journal/generation-1.jsonl"),
            ),
            (
                "feedback-interrupted/form-0001/retire/generation-0.jsonl",
                4,
                read("form-0001/retire/generation-0.jsonl"),
            ),
        ];
        assert_eq!(fixtures.len(), 11);
        assert_eq!(
            fixtures
                .iter()
                .map(|(_, _, text)| text.lines().count())
                .sum::<usize>(),
            37
        );
        for (name, expected_count, text) in fixtures {
            assert_eq!(text.lines().count(), expected_count, "{name}: line count");
            for (line, contents) in text.lines().enumerate() {
                let label = format!("{name}:{}", line + 1);
                let value: Value = serde_json::from_str(contents).expect(&label);
                let mut expected = Vec::new();
                if name.ends_with(".flows.jsonl") {
                    expected.push(value["cid"].as_str().unwrap().parse().unwrap());
                    let record: FlowRecord =
                        serde_json::from_value(value["record"].clone()).unwrap();
                    let FlowRecord::Edge(edge) = record else {
                        panic!("{label}: expected edge fixture")
                    };
                    expected.extend(edge.sealed_cid);
                    expected.extend(edge.to_resource);
                } else {
                    let entry: Entry = serde_json::from_value(value.clone()).unwrap();
                    expected.push(entry.cid);
                    if let Some(capacity) = entry.policy.capacity {
                        expected.push(capacity.policy_cid.parse().unwrap());
                    }
                    match entry.record {
                        Feedback::Occurrence(_) => {}
                        Feedback::Interpretation { occurrences, .. } => {
                            expected.extend(occurrences)
                        }
                        Feedback::CommitmentLink {
                            occurrence,
                            commitment,
                        } => expected.extend([occurrence, commitment]),
                        Feedback::EvidenceLink {
                            occurrence,
                            evidence,
                            ..
                        } => expected.extend([occurrence, evidence]),
                    }
                }
                assert_references(&label, &value, &expected);
            }
        }
    }
}
