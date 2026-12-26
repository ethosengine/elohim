//! Operator-side rehearsal. The bridge only translates external observations.
//! All promises and simulated times below belong to this disposable fixture.
//! No real identity, sidecar, registry or network standing is changed.
use chrono::{DateTime, TimeDelta, Utc};
use elohim_blob_store::{store::fanout_path, BlobStore};
use elohim_epr::{
    address::{compute_bytes_cid, ByteCid},
    algedonic::{AlgedonicLatch, Hysteresis, LatchConfig, LatchSense, LatchTransition, Reading},
    measure::Period,
};
use elohim_epr_rea::{
    atom_cid,
    fold::{metered_service, MeterError, MeterFault, ServiceReceipt},
    stock_over_window, AgentRef, Bound, Commitment, CommitmentState, FlowEvent, Intent, Magnitude,
    ReaVerb, ResourceSpec, Window,
};
use jenkins_bridge::{
    offer::{offer_cid, parse_offer},
    translate::{parse_graph, parse_wfapi, translate, DEFAULT_JENKINS, STAGE_UNIT},
    Observation,
};
use std::{collections::BTreeMap, path::Path};

const GRAPH: &[u8] = include_bytes!("fixtures/orchestrator-1903.actual-build-graph.json");
const STAGES: &str = include_str!("fixtures/edge-1483.wfapi.json");
const READER: &str = "human:developer";
const FIRST: &str = "human:matthew";
const SECOND: &str = "human:jessica";

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-09-25T00:00:00Z")
        .unwrap()
        .to_utc()
        + TimeDelta::seconds(seconds)
}

fn count(value: u64, unit: &str) -> Magnitude {
    Magnitude::Count {
        value: value as f64,
        unit: unit.into(),
    }
}

fn promise(provider: &str, unit: &str, quantity: u64) -> Commitment {
    Commitment {
        provider: AgentRef(provider.into()),
        receiver: AgentRef(READER.into()),
        action: ReaVerb::DeliverService,
        in_scope_of: *compute_bytes_cid(GRAPH).as_cid(),
        resource_spec: ResourceSpec {
            classified_as: vec![
                "custody:stocked".into(),
                format!("worker:{provider}/pantry"),
            ],
            quantity: Some(count(quantity, unit)),
        },
        state: CommitmentState::Active,
        valid_from: Some(at(0).to_rfc3339()),
        valid_until: Some(at(120).to_rfc3339()),
        bound: Some(Bound::new(GRAPH.len() as f64, "bytes".into(), 85.).unwrap()),
        satisfies: vec![],
    }
}

// Only the fixture creates these grants. The service can neither mint a
// grant nor promote a successful Jenkins observation to a grant.
fn active(grant: &Commitment, now: i64) -> bool {
    let instant = |value: &Option<String>| DateTime::parse_from_rfc3339(value.as_deref()?).ok();
    grant.state == CommitmentState::Active
        && instant(&grant.valid_from).is_some_and(|start| start <= at(now))
        && instant(&grant.valid_until).is_some_and(|end| at(now) < end)
}

#[derive(Debug, PartialEq)]
struct Deposit {
    id: ByteCid,
    grant: cid::Cid,
    at: i64,
}

struct Pantry {
    worker: AgentRef,
    hosting: Commitment,
    store: BlobStore,
    provider: &'static str,
    grant: Option<Commitment>,
}

impl Pantry {
    async fn new(root: &Path, provider: &'static str, seconds: u64) -> Self {
        // Hosting and supplying disk are separate promises. The fixture names
        // a local worker, never a human signing key or a Jenkins claim.
        let worker = AgentRef(format!("agent:pantry@{provider}"));
        let mut hosting = promise(provider, "workers", 1);
        hosting.receiver = worker.clone();
        hosting.resource_spec.classified_as = vec!["hosted-cell".into()];
        hosting.bound = None;
        Self {
            worker,
            hosting,
            store: BlobStore::open_owner(root.join("pantry")).await.unwrap(),
            provider,
            grant: Some(promise(
                provider,
                "byte-seconds",
                GRAPH.len() as u64 * seconds,
            )),
        }
    }

    fn authorize(
        &self,
        cid: &ByteCid,
        reader: &str,
        now: i64,
    ) -> Result<&Commitment, &'static str> {
        let grant = self.grant.as_ref().ok_or("missing")?;
        if !active(&self.hosting, now)
            || self.hosting.receiver != self.worker
            || self.hosting.provider.0 != self.provider
            || self.hosting.in_scope_of != grant.in_scope_of
            || !active(grant, now)
            || grant.provider.0 != self.provider
            || grant.receiver.0 != reader
            || grant.in_scope_of != *cid.as_cid()
            || grant.action != ReaVerb::DeliverService
            || grant
                .resource_spec
                .classified_as
                .first()
                .map(String::as_str)
                != Some("custody:stocked")
            || grant.resource_spec.classified_as.get(1)
                != Some(&format!("worker:{}/pantry", self.provider))
        {
            return Err("denied");
        }
        Ok(grant)
    }

    async fn stock(&self, bytes: &[u8], now: i64) -> Result<Deposit, &'static str> {
        let id = compute_bytes_cid(bytes);
        let grant = self.authorize(&id, READER, now)?;
        let limit = grant.bound.as_ref().ok_or("unbounded")?;
        if limit.validate().is_err() || limit.unit != "bytes" || limit.sense.is_some() {
            return Err("unsupported limit");
        }
        if !self.store.holds_verified(&id)
            && self
                .store
                .stats()
                .total_bytes
                .saturating_add(bytes.len() as u64) as f64
                > limit.limit
        {
            return Err("pressure");
        }
        let stored = self.store.store(bytes).await.map_err(|_| "store")?;
        if stored.cid != id || !self.store.holds_verified(&id) {
            return Err("unverified");
        }
        Ok(Deposit {
            id,
            grant: atom_cid(grant).unwrap(),
            at: now,
        })
    }

    async fn draw(&self, id: &ByteCid, reader: &str, now: i64) -> Result<Vec<u8>, &'static str> {
        self.authorize(id, reader, now)?;
        self.store
            .get(id)
            .await
            .map(|b| b.to_vec())
            .map_err(|_| "unavailable")
    }
}

#[tokio::test]
async fn checks_each_operation() {
    let root = tempfile::tempdir().unwrap();
    let mut worker = Pantry::new(root.path(), FIRST, 10).await;
    let id = worker.stock(GRAPH, 0).await.unwrap().id;
    let stranger = worker.draw(&id, "human:stranger", 1).await.unwrap_err();
    assert_eq!(stranger, "denied");
    assert_eq!(worker.draw(&id, READER, 120).await, Err("denied"));
    worker.grant.as_mut().unwrap().resource_spec.classified_as[0] = "custody:drawn".into();
    assert_eq!(worker.draw(&id, READER, 1).await, Err("denied"));
    worker.grant.as_mut().unwrap().resource_spec.classified_as[0] = "custody:stocked".into();
    assert_eq!(worker.stock(b"unrelated", 1).await, Err("denied"));
    worker.hosting.state = CommitmentState::Revoked;
    assert_eq!(worker.draw(&id, READER, 1).await, Err("denied"));
    worker.hosting.state = CommitmentState::Active;
    worker.worker = AgentRef("agent:someone-else".into());
    assert_eq!(worker.draw(&id, READER, 1).await, Err("denied"));
    worker.worker = worker.hosting.receiver.clone();
    let mut grant = worker.grant.take().unwrap();
    let missing = worker.draw(&id, READER, 1).await.unwrap_err();
    assert_eq!(missing, "missing");
    grant.state = CommitmentState::Revoked;
    worker.grant = Some(grant);
    let withdrawn = worker.draw(&id, READER, 1).await.unwrap_err();
    assert_eq!(withdrawn, "denied");
    println!(
        "{}",
        serde_json::json!({"missing":missing,"withdrawn":withdrawn,"stranger":stranger})
    );
    assert_eq!(worker.stock(GRAPH, 1).await, Err("denied"));
}

#[tokio::test]
async fn pressure_protects_existing_draws() {
    let root = tempfile::tempdir().unwrap();
    let mut worker = Pantry::new(root.path(), FIRST, 10).await;
    let id = worker.stock(GRAPH, 0).await.unwrap().id;
    // A second eligible deposit competes for the same disk budget.
    let other = b"another build";
    let original = worker.grant.clone();
    worker.grant.as_mut().unwrap().in_scope_of = *compute_bytes_cid(other).as_cid();
    worker.hosting.in_scope_of = *compute_bytes_cid(other).as_cid();
    let refusal = worker.stock(other, 1).await.unwrap_err();
    assert_eq!(refusal, "pressure");
    worker.hosting.in_scope_of = *id.as_cid();
    worker.grant = original;
    let existing = worker.draw(&id, READER, 2).await.unwrap();
    assert_eq!(existing, GRAPH);
    println!(
        "{}",
        serde_json::json!({"refusal":refusal,"readable":existing == GRAPH})
    );
}

fn event(grant: &Commitment, action: ReaVerb, quantity: Magnitude, now: i64) -> FlowEvent {
    FlowEvent {
        action,
        provider: grant.provider.clone(),
        receiver: grant.receiver.clone(),
        resource: grant.in_scope_of,
        quantity,
        process: None,
        in_scope_of: grant.in_scope_of,
        fulfills: if action == ReaVerb::DeliverService {
            vec![atom_cid(grant).unwrap()]
        } else {
            vec![]
        },
        satisfies: vec![],
        occurred_at: at(now).to_rfc3339(),
        classified_as: grant.resource_spec.classified_as.clone(),
    }
}

fn availability(id: &ByteCid, history: &[FlowEvent], now: i64) -> f64 {
    let window = Window {
        start: at(0).to_rfc3339(),
        end: at(now + 1).to_rfc3339(),
        per: Period::Second,
        periods: (now + 1) as f64,
    };
    stock_over_window(id.as_cid(), history, &window, "verified-holders")
        .unwrap()
        .level
        .value
}

fn stage_time() -> (f64, usize) {
    let offer = parse_offer(
        "jenkins-edge-pipeline.offer.md",
        include_str!("../../.epr-meta/offers/jenkins-edge-pipeline.offer.md"),
    )
    .unwrap();
    let graph = parse_graph(std::str::from_utf8(GRAPH).unwrap()).unwrap();
    let run = translate(
        &parse_wfapi(STAGES).unwrap(),
        Some(&graph),
        &offer.declaration().spec(),
        offer_cid(&offer).unwrap(),
        DEFAULT_JENKINS,
    )
    .unwrap();
    assert_eq!(run.build, 1483);
    let mut millis = 0.;
    let mut fulfillments = 0;
    for item in run.observations {
        if let Observation::Event(e) = item {
            fulfillments += e.fulfills.len();
            assert!(e.fulfills.is_empty() && e.satisfies.is_empty());
            if let Magnitude::Count { unit, value } = e.quantity {
                if unit == STAGE_UNIT {
                    assert_eq!(e.provider.0, "service:jenkins");
                    millis += value;
                }
            }
        }
    }
    assert!(millis > 0.);
    (millis, fulfillments)
}

// Return one receipt only after the receiver can verify the whole payload.
async fn receive(
    target: &BlobStore,
    grant: &Commitment,
    data: &[u8],
    now: i64,
) -> Option<FlowEvent> {
    let expected = compute_bytes_cid(data);
    if *expected.as_cid() != grant.in_scope_of || !active(grant, now) {
        return None;
    }
    let result = target.store(data).await.ok()?;
    if result.cid != expected || !target.holds_verified(&result.cid) {
        return None;
    }
    Some(event(
        grant,
        ReaVerb::DeliverService,
        count(result.byte_len, "bytes"),
        now,
    ))
}

// The opening check comes from the successful deposit. Only the closing
// check is performed here. Neither endpoint witnesses continuous availability.
fn interval(worker: &Pantry, deposit: &Deposit, until: i64) -> Result<FlowEvent, &'static str> {
    let grant = worker.authorize(&deposit.id, READER, until)?;
    if deposit.grant != atom_cid(grant).unwrap()
        || until <= deposit.at
        || !worker.store.holds_verified(&deposit.id)
    {
        return Err("unverified interval");
    }
    Ok(event(
        grant,
        ReaVerb::DeliverService,
        count(
            GRAPH.len() as u64 * (until - deposit.at) as u64,
            "byte-seconds",
        ),
        until,
    ))
}

#[tokio::test]
async fn both_checks_and_delivery_must_be_in_term() {
    let root = tempfile::tempdir().unwrap();
    let worker = Pantry::new(root.path(), FIRST, 10).await;
    let id = compute_bytes_cid(GRAPH);
    let delivery = promise(FIRST, "bytes", GRAPH.len() as u64);
    for now in [-1, 120] {
        assert!(receive(&worker.store, &delivery, GRAPH, now)
            .await
            .is_none());
        assert!(!worker.store.holds_verified(&id));
        assert_eq!(worker.stock(GRAPH, now).await, Err("denied"));
    }
    let deposit = worker.stock(GRAPH, 5).await.unwrap();
    assert!(interval(&worker, &deposit, 4).is_err());
    assert_eq!(
        interval(&worker, &deposit, 10).unwrap().quantity,
        count(GRAPH.len() as u64 * 5, "byte-seconds")
    );
    assert!(interval(&worker, &deposit, 120).is_err());
    worker.store.delete(&id).await.unwrap();
    assert!(interval(&worker, &deposit, 20).is_err());
}

#[tokio::test]
async fn offline_draw_and_repair() {
    let root = tempfile::tempdir().unwrap();
    let first = Pantry::new(&root.path().join("first"), FIRST, 10).await;
    let source = BlobStore::open_owner(root.path().join("producer"))
        .await
        .unwrap();
    let id = source.store(GRAPH).await.unwrap().cid;
    let initial = first
        .stock(&source.get(&id).await.unwrap(), 0)
        .await
        .unwrap();
    assert_eq!(initial.id, id);
    source.delete(&id).await.unwrap();
    assert!(source.get(&id).await.is_err());
    drop(source);

    let grant = first.grant.as_ref().unwrap();
    let mut history = vec![event(
        grant,
        ReaVerb::Produce,
        count(1, "verified-holders"),
        0,
    )];
    let working = BlobStore::open_owner(root.path().join("developer"))
        .await
        .unwrap();
    let mut delivery = promise(FIRST, "bytes", GRAPH.len() as u64);
    delivery.resource_spec.classified_as[0] = "serve-blob".into();
    delivery.bound = None;
    let request = atom_cid(&delivery).unwrap();
    let data = first.draw(&id, READER, 1).await.unwrap();
    assert_eq!(data, GRAPH);
    assert!(receive(&working, &delivery, &data[..data.len() / 2], 1)
        .await
        .is_none());
    assert!(!working.holds_verified(&id));
    let receipt = receive(&working, &delivery, &data, 2).await.unwrap();
    assert_eq!(working.get(&id).await.unwrap().as_ref(), GRAPH);
    let once = metered_service(
        &delivery,
        id.as_cid(),
        [ServiceReceipt::delivery(request, &receipt)],
    )
    .unwrap();
    let replay = metered_service(
        &delivery,
        id.as_cid(),
        [ServiceReceipt::delivery(request, &receipt); 2],
    )
    .unwrap();
    assert_eq!(once, replay);
    assert_eq!(once.event_count, 1);
    assert_eq!(once.fulfilled_quantity, GRAPH.len() as f64);
    assert_eq!(availability(&id, &history, 2), 1.);

    let held = interval(&first, &initial, 10).unwrap();
    let target = atom_cid(grant).unwrap().to_string();
    // The byte quota governs deposits. Loss is a separate bound on the
    // number of missing pledged copies, even while a working copy exists.
    let loss = Bound::new(1., "missing-holders".into(), 85.).unwrap();
    let mut latch = AlgedonicLatch::open(
        LatchConfig {
            declarer: FIRST.into(),
            target: target.clone(),
            bound_ref: atom_cid(&loss).unwrap().to_string(),
            limit: loss.limit,
            sense: LatchSense::Ceiling,
            hysteresis: Hysteresis {
                threshold_pct: loss.threshold_pct,
                reset_pct: 0.,
                dwell_s: 2,
            },
        },
        root.path().join("feedback.json"),
    )
    .unwrap();
    let payload = fanout_path(&first.store.root_dir().join("blobs"), &id.to_string());
    std::fs::write(payload, b"damaged disk").unwrap();
    // The disk failure affects the independently readable chunk lane too.
    let chunk = fanout_path(&first.store.root_dir().join("chunks"), &id.to_string());
    if chunk.is_file() {
        std::fs::write(chunk, b"damaged disk").unwrap();
    }
    let damage = first.draw(&id, READER, 11).await.unwrap_err();
    assert_eq!(damage, "unavailable");
    assert!(!first.store.holds_verified(&id));
    history.push(event(
        grant,
        ReaVerb::Consume,
        count(1, "verified-holders"),
        11,
    ));
    let missing = 1. - availability(&id, &history, 11);
    assert_eq!(missing, 1.);
    let Some(LatchTransition::Breach(signal)) =
        latch.observe(missing, at(11), Reading::Active).unwrap()
    else {
        panic!("loss of the only pledged holder must raise a breach")
    };
    assert_eq!(signal.target, target);
    let repair = Intent {
        raised_by: grant.provider.clone(),
        action: ReaVerb::Work,
        in_scope_of: atom_cid(grant).unwrap(),
        resource_spec: ResourceSpec {
            classified_as: vec!["repair:disk".into(), id.to_string()],
            quantity: None,
        },
    };
    let mut pending_repairs = BTreeMap::new();
    let repair_id = atom_cid(&repair).unwrap();
    pending_repairs.insert(repair.in_scope_of, repair);
    assert!(working.holds_verified(&id));
    assert!(latch
        .observe(missing, at(14), Reading::Active)
        .unwrap()
        .is_none());

    let second = Pantry::new(&root.path().join("second"), SECOND, 20).await;
    let other = second.grant.as_ref().unwrap();
    assert_ne!(atom_cid(other).unwrap(), atom_cid(grant).unwrap());
    let replacement = second
        .stock(&working.get(&id).await.unwrap(), 15)
        .await
        .unwrap();
    assert_eq!(replacement.id, id);
    assert_eq!(second.draw(&id, READER, 15).await.unwrap(), GRAPH);
    let restoration = event(other, ReaVerb::Produce, count(1, "verified-holders"), 15);
    let cause = atom_cid(&restoration).unwrap().to_string();
    history.push(restoration);
    let closed = Reading::Closed { cause_ref: &cause };
    assert!(latch
        .observe(1. - availability(&id, &history, 15), at(15), closed)
        .unwrap()
        .is_none());
    assert!(second.store.holds_verified(&id));
    let Some(LatchTransition::Recovered(recovered)) = latch
        .observe(1. - availability(&id, &history, 17), at(17), closed)
        .unwrap()
    else {
        panic!("verified availability must recover after dwell")
    };
    recovered.validate().unwrap();
    assert_eq!(recovered.target, target);
    assert_eq!(recovered.evidence.cause_ref, cause);
    let pending = pending_repairs.get(&initial.grant).unwrap();
    let pending_id = atom_cid(pending).unwrap();
    assert_eq!(pending_id, repair_id);
    assert_eq!(pending.in_scope_of.to_string(), signal.target);
    let restored = interval(&second, &replacement, 35).unwrap();
    let mut totals = BTreeMap::new();
    let mut replayed = BTreeMap::new();
    for (pledge, deposit, service) in [(grant, initial, held), (other, replacement, restored)] {
        let from = at(deposit.at).to_rfc3339();
        let operation = atom_cid(&(deposit.grant, &from, &service.occurred_at)).unwrap();
        let evidence = ServiceReceipt {
            operation,
            event: &service,
            started_at: Some(&from),
        };
        let single = metered_service(pledge, id.as_cid(), [evidence]).unwrap();
        let folded = metered_service(pledge, id.as_cid(), [evidence; 2]).unwrap();
        assert_eq!(single, folded);
        assert_eq!(folded.ratio(), Some(1.));
        totals.insert(pledge.provider.0.clone(), single.fulfilled_quantity);
        replayed.insert(pledge.provider.0.clone(), folded.fulfilled_quantity);
    }
    assert_eq!(totals.len(), 2);
    assert!(!totals.contains_key(READER));
    assert_eq!(totals[FIRST], GRAPH.len() as f64 * 10.);
    assert_eq!(totals[SECOND], GRAPH.len() as f64 * 20.);
    let (stage_ms, jenkins_fulfillments) = stage_time();
    println!(
        "{}",
        serde_json::json!({
            "rehearsal":true,"simulatedClock":true,"artifact":id.to_string(),
            "hostingGrant":atom_cid(&first.hosting).unwrap().to_string(),
            "worker":first.worker.0,"sponsor":first.hosting.provider.0,
            "deliveryReceipt":atom_cid(&receipt).unwrap().to_string(),
            "archive":"orchestrator#1903","observed":"elohim-edge#1483",
            "stageMs":stage_ms,"jenkinsFulfillments":jenkins_fulfillments,"cpuSeconds":null,"energyWh":null,"memoryByteSeconds":null,
            "deliveredBytes":once.fulfilled_quantity,"custodyByteSeconds":totals,
            "replay":{"deliveredBytes":replay.fulfilled_quantity,"custodyByteSeconds":replayed},
            "damageRefusal":damage,"shortfall":signal,"replacementGrant":atom_cid(other).unwrap().to_string(),
            "replacementProvider":other.provider.0,"availability":recovered,
            "repairId":repair_id.to_string(),"pendingRepairId":pending_id.to_string(),
            "repairForReview":{"action":pending.action,"raisedBy":pending.raised_by,
                "inScopeOf":pending.in_scope_of.to_string(),"resourceSpec":pending.resource_spec}
        })
    );
}

#[test]
fn contradictory_receipts_are_not_additive() {
    let grant = promise(FIRST, "bytes", 10);
    let request = atom_cid(&grant).unwrap();
    let valid = event(&grant, ReaVerb::DeliverService, count(10, "bytes"), 1);
    let mut bad = valid.clone();
    bad.quantity = count(9, "bytes");
    for pair in [[&valid, &bad], [&bad, &valid]] {
        assert_eq!(
            metered_service(
                &grant,
                &grant.in_scope_of,
                pair.map(|e| ServiceReceipt::delivery(request, e))
            ),
            Err(MeterError::Receipt {
                operation: request,
                cause: MeterFault::Conflict
            })
        );
    }
}
