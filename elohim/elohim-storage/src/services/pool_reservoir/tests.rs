use super::*;
use chrono::TimeDelta;
use futures::FutureExt;

fn grant() -> MishpatCommitment {
    MishpatCommitment {
        cid: "grant".into(),
        action: "replicates-commons".into(),
        scope: "replicates-commons".into(),
        provider: "maker".into(),
        recipient: "library".into(),
        bounds_json: r#"{"commons_bytes":100,"reach_ceiling":"commons","rate_per_minute":1}"#
            .into(),
        valid_from: "2001-01-01T00:00:00Z".into(),
        valid_until: "2100-01-01T00:00:00Z".into(),
        revoked_at: None,
        state: "active".into(),
        dht_anchor_hash: Some("anchor".into()),
        created_at: String::new(),
        updated_at: String::new(),
    }
}

const DATA: &[u8] = b"release";

fn fixture() -> (Policy, Authority, Demand) {
    let cid = compute_bytes_cid(DATA);
    let expires = Utc::now() + TimeDelta::minutes(1);
    let bytes = DATA.len() as u64;
    let policy = Policy {
        storage_level: 3,
        allocations: vec![Allocation {
            device: "nas".into(),
            supplier: "workshop".into(),
            recipient: "library".into(),
            commitment: "grant".into(),
            object: cid.to_string(),
            bytes,
        }],
        ..Default::default()
    };
    let authority = Authority {
        device: "nas".into(),
        provider: "maker".into(),
        supplier: "workshop".into(),
        recipient: "library".into(),
        pledge: grant(),
        bands: Bands {
            commons: 100,
            headroom: 100,
            ..Default::default()
        },
        reserve: 80,
        expires,
    };
    let demand = Demand {
        recipient: "library".into(),
        cid,
        bytes,
        expires,
    };
    (policy, authority, demand)
}

#[test]
fn bands_use_post_runtime_bytes_and_free_space_independently() {
    let mut policy = Policy {
        runtime_reserve_bytes: 100,
        ..Default::default()
    };
    policy.quota.disk_bytes = Some(1100);
    let mut sample = CapacityMeasurement {
        used_bytes: 10,
        total_bytes: 2000,
        free_bytes: 600,
        stewarded_bytes: 0,
    };
    let bands = policy.bands(&sample, 3, 20);
    assert_eq!(bands.headroom, 100);
    assert_eq!(
        bands.own + bands.dwelling + bands.collective + bands.commons,
        1000
    );
    assert!(bands.commons > 0);
    assert_eq!(
        policy.bands(&sample, 2, 20),
        Bands {
            own: 1000,
            ..Default::default()
        }
    );
    sample.used_bytes = 975;
    assert_eq!(policy.bands(&sample, 3, 20).headroom, 25);
    sample.free_bytes = 10;
    assert_eq!(policy.bands(&sample, 3, 20).headroom, 0);
}

#[test]
fn requires_both_scoped_consent_and_named_device_allocation() {
    let (mut p, a, d) = fixture();
    let now = Utc::now();
    assert!(a.admits(&p, &d, now));
    assert!(!a.admits(&Policy::default(), &d, now));
    assert!(!a.admits(&p, &d, d.expires));
    let denials: &[fn(&mut Authority)] = &[
        |a: &mut Authority| a.pledge.recipient.clear(),
        |a| a.pledge.state = "proposed".into(),
        |a| a.pledge.revoked_at = Some("withdrawn".into()),
        |a| a.pledge.dht_anchor_hash = None,
        |a| a.pledge.valid_until = a.pledge.valid_from.clone(),
        |a| a.pledge.bounds_json = "{}".into(),
        |a| a.pledge.provider = "other".into(),
        |a| a.device = "alias".into(),
        |a| a.supplier = a.recipient.clone(),
        |a| a.bands.commons = 6,
        |a| a.bands.headroom = 86,
    ];
    for deny in denials {
        let (_, mut other, _) = fixture();
        deny(&mut other);
        assert!(!other.admits(&p, &d, now));
    }
    p.allocations.push(p.allocations[0].clone());
    assert!(!a.admits(&p, &d, now));
}

#[tokio::test]
async fn race_cancel_withdraw_and_mismatched_bytes_never_spend_twice() {
    let (p, _, d) = fixture();
    let store = BlobStore::new_memory().with_reservoir(p);
    let resolve = || Some(fixture().1);
    {
        let mut held = std::pin::pin!(store.restore_public(&d, resolve, std::future::pending));
        assert!(held.as_mut().now_or_never().is_none());
        assert_eq!(
            store
                .restore_public(&d, resolve, || async { panic!("duplicate") })
                .await,
            Outcome::Intent
        );
    }
    let mut authority = Some(fixture().1);
    assert_eq!(
        store
            .restore_public(&d, || authority.take(), || async { Some(DATA.to_vec()) })
            .await,
        Outcome::Intent
    );
    assert_eq!(
        store
            .restore_public(&d, resolve, || async { Some(vec![0; DATA.len()]) })
            .await,
        Outcome::Intent
    );
    assert!(store.get(&d.cid).await.is_err());
    assert_eq!(
        store
            .restore_public(&d, resolve, || async { Some(DATA.to_vec()) })
            .await,
        Outcome::Restored
    );
}

#[test]
fn scope_aliases_expiry_pressure_and_recovery_margin() {
    let now = Utc::now();
    let at = |n| now + TimeDelta::seconds(n);
    let cid = compute_bytes_cid(DATA);
    let read = |scope, volume, headroom| Reading {
        scope,
        volume,
        cid,
        verified: true,
        headroom,
        expires: at(90),
    };
    let mut rows = [
        read("a", "disk", 50),
        read("a", "disk", 40),
        read("b", "remote", 200),
    ];
    let stock = |rows: &[Reading<'_>], n| PoolStock::observe("a", cid, n, rows, now).unwrap();
    let under = stock(&rows, 2);
    rows.reverse();
    assert_eq!(
        stock(&rows, 2).coverage.rollup_hash,
        under.coverage.rollup_hash
    );
    assert_eq!(under.headroom, 40);
    assert_eq!(under.coverage.deficit.measure(), 1);
    let mut ctl = Controller::new(50, 80.0, TimeDelta::seconds(5), TimeDelta::seconds(10)).unwrap();
    let low = stock(&rows, 1);
    let healthy = stock(&[read("a", "disk", 70)], 1);
    assert_eq!(ctl.sample(Some(&low), None, now), Pressure::Watch);
    assert_eq!(ctl.sample(Some(&healthy), None, at(2)), Pressure::Stable);
    assert_eq!(ctl.sample(Some(&low), None, at(3)), Pressure::Watch);
    assert_eq!(ctl.sample(Some(&low), None, at(8)), Pressure::Request);
    let edge = stock(&[read("a", "disk", 52)], 1);
    assert_eq!(ctl.sample(Some(&edge), None, at(9)), Pressure::Cooling);
    // A loss interrupts the cooldown of a capacity request. A replay cannot.
    assert_eq!(ctl.sample(Some(&under), None, at(10)), Pressure::Request);
    assert_eq!(ctl.sample(Some(&healthy), None, at(9)), Pressure::Unknown);
    assert_eq!(ctl.sample(Some(&under), None, at(11)), Pressure::Cooling);
    assert_eq!(ctl.sample(Some(&under), None, at(12)), Pressure::Cooling);
    let worse = stock(&rows, 3);
    assert_eq!(ctl.sample(Some(&worse), None, at(13)), Pressure::Request);
    assert_eq!(ctl.sample(None, None, at(14)), Pressure::Unknown);
    assert_eq!(ctl.sample(Some(&worse), None, at(15)), Pressure::Cooling);
    assert_eq!(ctl.sample(Some(&healthy), None, at(16)), Pressure::Stable);
    assert_eq!(ctl.sample(Some(&under), None, at(17)), Pressure::Request);
    assert_eq!(ctl.sample(Some(&under), None, at(90)), Pressure::Unknown);
    assert!(PoolStock::observe("a", cid, 1, &rows, at(90)).is_none());
    assert!(PoolStock::observe("unseen", cid, 1, &rows, now).is_none());
}

#[test]
fn a_replayed_receipt_and_another_scope_do_not_replenish_this_pool() {
    use elohim_epr::measure::Period;
    use elohim_epr::witness::{Magnitude, ReaVerb};
    use elohim_epr_rea::atom_cid;
    use elohim_epr_rea::model::{AgentRef, FlowEvent};
    use elohim_epr_rea::stock::Window;
    let id = |name| atom_cid(&serde_json::json!({"fixture":name})).unwrap();
    let scope = id("library");
    let resource = id("bytes");
    let event = |action, in_scope_of, value| FlowEvent {
        action,
        provider: AgentRef("workshop".into()),
        receiver: AgentRef("library".into()),
        resource,
        quantity: Magnitude::Count {
            value,
            unit: "B".into(),
        },
        process: None,
        in_scope_of,
        fulfills: vec![],
        satisfies: vec![],
        classified_as: vec![],
        occurred_at: "2026-12-30T00:30:00Z".into(),
    };
    let produce = event(ReaVerb::Produce, scope, 3.0);
    let ledger = [
        produce.clone(),
        event(ReaVerb::Consume, scope, 5.0),
        event(ReaVerb::Produce, id("elsewhere"), 100.0),
        produce,
    ]
    .into_iter()
    .map(|e| (atom_cid(&e).unwrap(), e))
    .collect();
    let window = Window {
        start: "2026-12-30T00:00:00Z".into(),
        end: "2026-12-30T01:00:00Z".into(),
        per: Period::Hour,
        periods: 1.0,
    };
    let rates = replenishment(&resource, &scope, &ledger, &window).unwrap();
    assert_eq!(rates.inflow.value, 3.0);
    assert_eq!(rates.outflow.value, 5.0);
    assert_eq!(rates.net_change().unwrap().value, -2.0);
}

#[test]
fn provider_projection_counts_current_commons_once_without_authorizing_named_draws() {
    use crate::db::{mishpat_commitments, models::NewMishpatCommitment};
    use crate::services::peer_capacity_service::compute_peer_capacity;
    let pool = crate::test_util::test_pool();
    let mut conn = pool.get().unwrap();
    for state in ["active", "proposed"] {
        let r = grant();
        let row = mishpat_commitments::upsert_with_anchor(
            &mut conn,
            NewMishpatCommitment {
                cid: state.into(),
                action: r.action,
                scope: r.scope,
                provider: r.provider,
                recipient: String::new(),
                bounds_json: r.bounds_json,
                valid_from: r.valid_from,
                valid_until: r.valid_until,
                revoked_at: None,
                state: state.into(),
                dht_anchor_hash: Some(format!("fixture-{state}")),
            },
        )
        .unwrap();
        let (p, mut a, d) = fixture();
        a.pledge = row;
        assert!(!a.admits(&p, &d, Utc::now()));
    }
    let view = compute_peer_capacity(&mut conn, "maker").unwrap();
    assert_eq!(view.pledges.commons_bytes, 100);
    assert_eq!(view.pledges.total_pledged_bytes, 100);
    mishpat_commitments::set_revoked_at(&mut conn, "active", &Utc::now().to_rfc3339()).unwrap();
    assert_eq!(
        compute_peer_capacity(&mut conn, "maker")
            .unwrap()
            .pledges
            .commons_bytes,
        0
    );
}

#[tokio::test]
async fn a_cancelled_upload_leaves_no_queue_debt_and_local_reads_still_work() {
    let store = BlobStore::new_memory().with_reservoir(Policy {
        upload_bytes_per_second: Some(1),
        ..Default::default()
    });
    let cid = store.store(DATA).await.unwrap().cid;
    assert!(store.pace_upload(DATA.len()).now_or_never().is_none());
    assert!(store.exchange.upload.try_lock().is_ok());
    assert_eq!(&store.get(&cid).await.unwrap()[..], DATA);
}

#[tokio::test]
async fn store_pressure_refuses_repair_until_headroom_returns() {
    const CAPACITY: u64 = 4096;
    let (mut policy, _, demand) = fixture();
    policy.quota.disk_bytes = Some(CAPACITY);
    policy.recovery_slots = Some(1);
    policy.inflight_bytes = Some(4096);
    let store = BlobStore::new_memory().with_reservoir(policy.clone());
    let committed = store.store(b"held").await.unwrap();
    let filler = store.store(&[1; 4092]).await.unwrap();
    let resolve = || {
        let mut authority = fixture().1;
        let used = store.stats().total_bytes;
        authority.bands = policy.bands(
            &CapacityMeasurement {
                used_bytes: used,
                total_bytes: CAPACITY,
                free_bytes: CAPACITY - used,
                stewarded_bytes: 4,
            },
            3,
            0,
        );
        Some(authority)
    };
    assert_eq!(store.stats().total_bytes, CAPACITY);
    assert_eq!(
        store
            .restore_public(&demand, resolve, || async { panic!("no headroom") })
            .await,
        Outcome::Intent
    );
    assert!(store.get(&demand.cid).await.is_err());
    assert_eq!(&store.get(&committed.cid).await.unwrap()[..], b"held");
    store.delete(&filler.cid).await.unwrap();
    assert_eq!(
        store
            .restore_public(&demand, resolve, || async { Some(DATA.to_vec()) })
            .await,
        Outcome::Restored
    );
    assert_eq!(&store.get(&demand.cid).await.unwrap()[..], DATA);
}
