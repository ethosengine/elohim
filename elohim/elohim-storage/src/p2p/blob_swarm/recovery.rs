//! Local admission for the storage instance. Waiters share neither replies nor
//! authority. Each reopens the verified unit after the prior writer finishes.
use elohim_epr::address::ByteCid;
use std::collections::{HashMap, HashSet};
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, Mutex, Weak,
};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard, Semaphore, SemaphorePermit};

/// A manifest can be stamped commons even for a private upload. Require a
/// positive anonymous reference in the local layout's application before
/// widening the search. An absent projection grants no additional targets.
pub(super) fn public_scope(conn: &mut diesel::SqliteConnection, cid: &ByteCid) -> Option<String> {
    use crate::db::{content_diesel, shard_manifests, AppContext};
    let scope = shard_manifests::get_manifest_by_blob_cid(conn, cid)
        .ok()??
        .h_app_id;
    let refs = crate::blob_reach::lookup_references(conn, &[cid.to_string()]).ok()?;
    let ids: Vec<_> = refs.into_iter().map(|r| r.content_id).collect();
    let ctx = AppContext::new(&scope);
    let rows = content_diesel::content_reaches_for_ids(conn, &ctx, &ids).ok()?;
    rows.iter()
        .any(|(_, reach)| {
            crate::blob_reach::serves_anonymously(reach)
                && crate::reach_verifier::rules::p2p_shard::permits_raw_placement(reach)
        })
        .then_some(scope)
}

/// The signed blob inventory and the shard-location projection can arrive
/// in either order. A recent announcement for a public unit may guide a
/// request to a connected peer. Only verified bytes discharge the request.
pub(super) fn include_announced_holders(
    conn: &mut diesel::SqliteConnection,
    scope: &str,
    fresh_after: &str,
    units: &[ByteCid],
    local: &HashMap<usize, Vec<u8>>,
    connected: &HashSet<String>,
    hosts: &mut HashMap<ByteCid, Vec<String>>,
) {
    use crate::db::shard_locations::{get_locations_for_shard, PEER_ANNOUNCED_STATUS};
    use crate::services::transport_resolve::resolve_agent_cid_to_libp2p;
    let Ok(cutoff) = chrono::DateTime::parse_from_rfc3339(fresh_after) else {
        return;
    };
    if connected.is_empty() {
        return;
    }
    let mut resolved = HashMap::new();
    // bounded-work: each distinct missing unit once and each agent once.
    let mut seen = HashSet::new();
    for (i, unit) in units.iter().enumerate() {
        if local.contains_key(&i) || !seen.insert(*unit) {
            continue;
        }
        let Ok(rows) = get_locations_for_shard(conn, &unit.to_string()) else {
            continue;
        };
        for row in rows {
            if row.status != PEER_ANNOUNCED_STATUS
                || row.h_app_id != scope
                || row
                    .last_verified
                    .as_deref()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .is_none_or(|at| at <= cutoff)
            {
                continue;
            }
            let dial = resolved.entry(row.peer_id.clone()).or_insert_with(|| {
                resolve_agent_cid_to_libp2p(conn, &row.peer_id).filter(|id| connected.contains(id))
            });
            if let Some(peer) = dial {
                let holders = hosts.entry(*unit).or_default();
                if !holders.contains(peer) {
                    holders.push(peer.clone());
                }
            }
        }
    }
}

pub(crate) struct Recovery {
    draws: AtomicU32,
    bytes: Semaphore,
    byte_limit: u32,
    peak: AtomicU32,
    slots: Semaphore,
    background: Semaphore,
    active: Mutex<HashMap<ByteCid, Weak<AsyncMutex<()>>>>,
}

pub(super) struct Admission<'a> {
    _unit: OwnedMutexGuard<()>,
    _bytes: Option<SemaphorePermit<'a>>,
    _slot: SemaphorePermit<'a>,
    _background: Option<SemaphorePermit<'a>>,
}

impl Recovery {
    pub(crate) fn new(limit: usize, byte_limit: Option<u32>) -> Self {
        let byte_limit = byte_limit
            .unwrap_or(u32::MAX)
            .min(Semaphore::MAX_PERMITS as u32);
        let limit = limit.clamp(1, Semaphore::MAX_PERMITS);
        Self {
            draws: AtomicU32::new(0),
            byte_limit,
            bytes: Semaphore::new(byte_limit as usize),
            peak: AtomicU32::new(0),
            slots: Semaphore::new(limit),
            // Leave one lane for a draw where the device supports parallelism.
            background: Semaphore::new(limit.saturating_sub(1).max(1)),
            active: Mutex::default(),
        }
    }

    /// Account for every concurrent candidate in a race. Avoid queuing
    /// forever behind a unit larger than this device can accept.
    pub(super) async fn reserve<'a>(
        &'a self,
        permit: &mut Admission<'a>,
        size: u64,
        fanout: usize,
    ) -> Option<usize> {
        let size = u32::try_from(size).ok()?.max(1);
        let width = fanout.max(1).min((self.byte_limit / size) as usize);
        if width == 0 {
            return None;
        }
        permit._bytes = Some(self.bytes.acquire_many(size * width as u32).await.ok()?);
        let active_bytes = self.active_bytes();
        self.peak.fetch_max(active_bytes, Ordering::Relaxed);

        Some(width)
    }

    pub(super) fn active_bytes(&self) -> u32 {
        self.byte_limit - self.bytes.available_permits() as u32
    }

    pub(super) fn explore(&self) -> bool {
        self.draws
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1)
            .is_multiple_of(crate::p2p::transport_paths::EXPLORE_EVERY)
    }

    pub(super) async fn admit(&self, cid: ByteCid, background: bool) -> Admission<'_> {
        let background = if background {
            Some(self.background.acquire().await.expect("private semaphore"))
        } else {
            None
        };
        let slot = self.slots.acquire().await.expect("private semaphore");
        let unit = {
            let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
            // bounded-work: one key per distinct active or waiting CID.
            // Reap weak handles left by completion and cancellation.
            active.retain(|_, lock| lock.strong_count() > 0);
            active.get(&cid).and_then(Weak::upgrade).unwrap_or_else(|| {
                let lock = Arc::new(AsyncMutex::new(()));
                active.insert(cid, Arc::downgrade(&lock));
                lock
            })
        };
        // A waiter on the same CID must not occupy the last draw slot.
        // Register new keys only under admission so the table stays bounded.
        let (guard, slot) = match unit.clone().try_lock_owned() {
            Ok(guard) => (guard, slot),
            Err(_) => {
                drop(slot);
                let guard = unit.lock_owned().await;
                (
                    guard,
                    self.slots.acquire().await.expect("private semaphore"),
                )
            }
        };
        Admission {
            _unit: guard,
            _bytes: None,
            _slot: slot,
            _background: background,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elohim_epr::address::compute_bytes_cid;
    use futures::FutureExt;

    #[test]
    fn manifest_reach_alone_never_expands_discovery() {
        use diesel::RunQueryDsl;
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let m = super::super::tests::chunked(b"no public reference yet");
        crate::db::shard_manifests::record_generated_manifest(&mut conn, "upload", "lamad", &m)
            .unwrap();
        let cid = &m.blob_cid;
        assert_eq!(public_scope(&mut conn, cid), None);
        for (scope, reach, expected) in [
            ("other", "commons", None),
            ("lamad", "private", None),
            ("lamad", "commons", Some("lamad")),
        ] {
            diesel::sql_query("INSERT INTO content (id,h_app_id,title,blob_cid,reach) VALUES (?, ?, 'trial', ?, ?)")
                .bind::<diesel::sql_types::Text,_>(format!("{scope}-{reach}"))
                .bind::<diesel::sql_types::Text,_>(scope)
                .bind::<diesel::sql_types::Text,_>(cid.to_string())
                .bind::<diesel::sql_types::Text,_>(reach)
                .execute(&mut conn).unwrap();
            assert_eq!(public_scope(&mut conn, cid).as_deref(), expected);
        }
    }

    #[test]
    fn current_shard_announcement_resolves_only_for_connected_peer_in_scope() {
        use crate::test_util::{bind_cross_signed, test_agent, test_pool};
        let pool = test_pool();
        let mut conn = pool.get().unwrap();
        let peer = bind_cross_signed(&mut conn, "james", [23; 32]);
        let units = [
            compute_bytes_cid(b"fresh"),
            compute_bytes_cid(b"wrong scope"),
            compute_bytes_cid(b"stale"),
        ];
        for (i, (scope, time)) in [("lamad", 2000), ("other", 2000), ("lamad", 500)]
            .into_iter()
            .enumerate()
        {
            crate::db::shard_locations::apply_peer_announced(
                &mut conn,
                &units[i].to_string(),
                &test_agent("james"),
                scope,
                time,
                None,
            )
            .unwrap();
        }
        let mut hosts = HashMap::new();
        for connected in [HashSet::new(), HashSet::from([peer.clone()])] {
            include_announced_holders(
                &mut conn,
                "lamad",
                "1970-01-01T00:00:01Z",
                &units,
                &HashMap::new(),
                &connected,
                &mut hosts,
            );
            assert_eq!(hosts.len(), connected.len());
        }
        assert_eq!(hosts[&units[0]], vec![peer]);
    }

    #[tokio::test]
    async fn reserves_capacity_for_draws_and_releases_cancelled_waiters() {
        let admission = Recovery::new(2, Some(10));
        let a = compute_bytes_cid(b"a");
        let b = compute_bytes_cid(b"b");
        let mut first = admission.admit(a, true).await;
        assert_eq!(admission.reserve(&mut first, 11, 1).await, None);
        assert_eq!(admission.reserve(&mut first, 6, 2).await, Some(1));
        {
            let mut second = admission.admit(b, false).await;
            assert!(admission
                .reserve(&mut second, 5, 1)
                .now_or_never()
                .is_none());
            assert_eq!(admission.reserve(&mut second, 4, 1).await, Some(1));
            assert_eq!(admission.peak.load(Ordering::Relaxed), 10);
        }
        assert_eq!(admission.bytes.available_permits(), 4);
        assert!(admission.admit(b, true).now_or_never().is_none());
        {
            let mut waiter = std::pin::pin!(admission.admit(a, false));
            assert!(waiter.as_mut().now_or_never().is_none());
            assert!(admission.admit(b, false).now_or_never().is_some());
        }
        drop(first);
        assert!(admission.admit(a, true).now_or_never().is_some());
        let one = Recovery::new(1, None);
        let active = one.admit(a, false).await;
        assert!(one.admit(b, true).now_or_never().is_none());
        drop(active);
        assert!(one.admit(b, true).now_or_never().is_some());
    }
}

#[cfg(test)]
mod restore {
    use super::super::{
        background_fetch, race_fetch_with_swarm, SwarmFetchParams, SwarmRaceOutcome,
    };
    use crate::blob_store::BlobStore;
    use crate::p2p::{blob_fetch::BlobFetchReply, P2PCommand};
    use elohim_epr::address::compute_bytes_cid;
    use std::{collections::HashSet, time::Duration};
    use tokio::sync::mpsc;

    /// Controlled scheduling probe. The network command is held at the
    /// responder until the deployment pull owns a real transfer. It cannot
    /// finish early and accidentally turn this into a warm-cache benchmark.
    #[tokio::test]
    async fn cold_68_mib_draw_during_queued_repairs() {
        use crate::services::pool_reservoir::Policy;
        use crate::sharding::{ShardConfig, ShardEncoder};
        use futures::FutureExt;
        use std::sync::atomic::Ordering;
        const MIB: usize = 1024 * 1024;
        const LIMIT: u32 = 8 * 1024 * 1024;
        let payload = crate::blob_store::tests::xorshift_bytes(68 * MIB);
        let (manifest, stripes) = ShardEncoder::new(ShardConfig::default())
            .encode(&payload, "application/octet-stream", "commons")
            .unwrap();
        let cid = manifest.blob_cid;
        let mut units: std::collections::HashMap<_, _> = stripes
            .into_iter()
            .flatten()
            .map(|data| (compute_bytes_cid(&data), data))
            .collect();
        let pool = crate::test_util::test_pool();
        crate::db::shard_manifests::record_generated_manifest(
            &mut pool.get().unwrap(),
            "cold",
            "lamad",
            &manifest,
        )
        .unwrap();
        let reader = BlobStore::new_memory().with_reservoir(Policy {
            recovery_slots: Some(2),
            inflight_bytes: Some(LIMIT),
            ..Default::default()
        });
        let peer = libp2p::PeerId::from(libp2p::identity::Keypair::generate_ed25519().public());
        // Inventory still includes the stopped publisher and an alias.
        let peers = vec!["offline".to_string(), peer.to_string(), peer.to_string()];
        let (tx, mut rx) = mpsc::channel(8);
        let params = SwarmFetchParams {
            cmd_tx: &tx,
            connected: &HashSet::from([peer.to_string()]),
            per_shard_parallelism: 3,
            total_inflight: 4,
            per_peer_timeout: Duration::from_secs(60),
            self_cid: "reader",
            blob_store: &reader,
        };
        let fresh = "2020-01-01T00:00:00Z";
        let pull = || background_fetch(&cid, peers.clone(), &pool, fresh, &params);
        let read = || race_fetch_with_swarm(&cid, peers.clone(), &pool, fresh, &params);
        let mut repair = Box::pin(pull());
        // Poll until the first background command reaches the remote end.
        let first = tokio::select! {
            response = rx.recv() => response.unwrap(),
            _ = &mut repair => panic!("repair completed without a transfer"),
        };
        assert_eq!(
            reader.recovery.get().unwrap().active_bytes(),
            4 * MIB as u32,
            "one reachable holder costs one reply even with stale inventory"
        );
        let mut queued = Box::pin(pull());
        assert!(queued.as_mut().now_or_never().is_none());
        let state = pool.state();
        assert_eq!(state.connections, state.idle_connections);
        assert!(pool.try_get().is_some());
        let mut foreground = Box::pin(read());
        assert!(foreground.as_mut().now_or_never().is_none());
        // The test joins two repairs and two foreground readers below.
        let responder = tokio::spawn(async move {
            let mut next = Some(first);
            let mut hits = 0;
            while let Some(P2PCommand::FetchBlob { cid, reply, .. }) = next {
                let bytes = units
                    .remove(&cid)
                    .expect("a verified unit is never fetched twice");
                hits += 1;
                let _ = reply.send(Ok(BlobFetchReply::Bytes(bytes)));
                next = rx.recv().await;
            }
            hits
        });
        let start = std::time::Instant::now();
        let (bg, a, b, second) = tokio::join!(repair, foreground, read(), queued);
        for result in [bg, a, b, second] {
            let (SwarmRaceOutcome::Hit { bytes, .. }
            | SwarmRaceOutcome::Reconstructible { bytes, .. }) = result
            else {
                panic!("missing bytes")
            };
            assert_eq!(bytes.len(), payload.len());
            assert_eq!(compute_bytes_cid(&bytes), cid);
        }
        let elapsed = start.elapsed();
        let guard = reader.recovery.get().unwrap();
        let peak = guard.peak.load(Ordering::Relaxed);
        assert!(peak > 0 && peak <= LIMIT);
        assert_eq!(guard.bytes.available_permits(), LIMIT as usize);
        assert_eq!(guard.slots.available_permits(), 2);
        drop(tx);
        let hits = responder.await.unwrap();
        assert!(hits >= manifest.stripes.len() * usize::from(manifest.erasure.data));
        eprintln!("controlled repair: bytes={} elapsed_ms={} transfers={hits} peak_bytes={peak} idle_db={}/{}",payload.len(),elapsed.as_millis(),state.idle_connections,state.connections);
    }

    #[tokio::test]
    async fn ordered_resume_shares_only_verified_progress_with_background_repair() {
        ordered_resume(None).await;
    }

    #[tokio::test]
    async fn zero_recovery_slots_preserve_a_persons_own_cold_read() {
        ordered_resume(Some(0)).await;
    }

    async fn ordered_resume(slots: Option<usize>) {
        let publisher = BlobStore::new_memory();
        let left = BlobStore::new_memory();
        let right = BlobStore::new_memory();
        let reader =
            BlobStore::new_memory().with_reservoir(crate::services::pool_reservoir::Policy {
                recovery_slots: slots,
                ..Default::default()
            });
        let a = b"first unit";
        let b = b"missing middle";
        let tail = b"x";
        let payload = [a.as_slice(), b, a, tail].concat();
        let mut manifest = super::super::tests::chunked(&payload);
        manifest.chunks.clear();
        for part in [a.as_slice(), b, a, tail] {
            manifest
                .chunks
                .extend(publisher.store(part).await.unwrap().chunks);
        }
        manifest.validate().unwrap();
        left.store(a).await.unwrap();
        right.store(tail).await.unwrap();
        drop(publisher);

        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        crate::db::shard_manifests::record_generated_manifest(
            &mut conn, "ordered", "lamad", &manifest,
        )
        .unwrap();
        let id = || libp2p::PeerId::from(libp2p::identity::Keypair::generate_ed25519().public());
        let (one, two) = (id(), id());
        let peers = vec![one.to_string(), two.to_string()];
        let (tx, mut rx) = mpsc::channel(8);
        let right = std::sync::Arc::new(right);
        let source = right.clone();
        drop(conn);
        let observed = pool.clone();
        let responder = tokio::spawn(async move {
            let mut hits = Vec::new();
            while let Some(P2PCommand::FetchBlob {
                cid,
                peer_id,
                reply,
            }) = rx.recv().await
            {
                let state = observed.state();
                assert_eq!(
                    state.idle_connections, state.connections,
                    "network wait retained a database connection"
                );
                let holder = if peer_id == one {
                    &left
                } else {
                    assert_eq!(peer_id, two);
                    &*source
                };
                let result = holder
                    .get(&cid)
                    .await
                    .map(|bytes| {
                        hits.push((peer_id, cid));
                        BlobFetchReply::Bytes(bytes.to_vec())
                    })
                    .map_err(|_| "not held".to_string());
                let _ = reply.send(result);
            }
            hits
        });
        let params = SwarmFetchParams {
            cmd_tx: &tx,
            connected: &peers.iter().cloned().collect::<HashSet<_>>(),
            per_shard_parallelism: 1,
            total_inflight: 2,
            per_peer_timeout: Duration::from_secs(2),
            self_cid: "reader",
            blob_store: &reader,
        };
        let fresh = "2020-01-01T00:00:00Z";
        let cid = &manifest.blob_cid;
        let partial = race_fetch_with_swarm(cid, peers.clone(), &pool, fresh, &params).await;
        assert!(matches!(
            partial,
            SwarmRaceOutcome::ManifestPersistedIncomplete {
                missing_shards: 1,
                ..
            }
        ));
        assert!(reader.get(cid).await.is_err());
        assert!(reader.get_range(cid, 0, 2).await.is_err());
        right.store(b).await.unwrap();

        let (repair, read) = tokio::join!(
            background_fetch(cid, peers.clone(), &pool, fresh, &params),
            race_fetch_with_swarm(cid, peers, &pool, fresh, &params)
        );
        let mut outcomes = vec![read];
        if slots == Some(0) {
            assert!(matches!(repair, SwarmRaceOutcome::NoCandidates));
        } else {
            outcomes.push(repair);
        }
        for outcome in outcomes {
            let SwarmRaceOutcome::Hit { bytes, .. } = outcome else {
                panic!("missing recovery")
            };
            assert_eq!(bytes, payload);
            assert_eq!(compute_bytes_cid(&bytes), *cid);
        }
        assert_eq!(&reader.get(cid).await.unwrap()[..], &payload);
        assert_eq!(
            &reader.get_range(cid, 8, 26).await.unwrap()[..],
            &payload[8..26]
        );
        drop(tx);
        let hits = responder.await.unwrap();
        assert_eq!(hits.len(), 3);
        assert!(hits.contains(&(one, compute_bytes_cid(a))));
        assert!(hits.contains(&(two, compute_bytes_cid(tail))));
        assert_eq!(hits.last(), Some(&(two, compute_bytes_cid(b))));
    }
}

/// The household profiles each admit two replies. Archive work may use
/// one lane and the shared upload clock, even with another unit queued.
#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn archive_yield_under_household_profiles() {
    use crate::{blob_store::BlobStore, services::pool_reservoir::Policy};
    use elohim_epr::address::compute_bytes_cid;
    use futures::FutureExt;
    use tokio::time::{timeout, Duration, Instant};

    const UNIT: u32 = 4 * 1024 * 1024;
    for (name, rate) in [("James", 4), ("Jessica", 32)] {
        let policy = Policy {
            recovery_slots: Some(2),
            inflight_bytes: Some(2 * UNIT),
            upload_bytes_per_second: Some(rate * 1024 * 1024),
            ..Default::default()
        };
        let recovery = Recovery::new(policy.recovery_slots.unwrap(), policy.byte_limit());
        let holder = BlobStore::new_memory().with_reservoir(policy);
        let transfer = |label: &'static [u8], background| {
            let recovery = &recovery;
            let holder = &holder;
            async move {
                let started = Instant::now();
                let mut permit = recovery.admit(compute_bytes_cid(label), background).await;
                let queued = started.elapsed();
                assert_eq!(recovery.reserve(&mut permit, UNIT.into(), 1).await, Some(1));
                let mut reply = holder.exchange.admit_reply(true).expect("reply slot");
                assert!(reply.reserve(UNIT.into()));
                assert!(holder.pace_upload(UNIT as usize).await);
                (queued, started.elapsed())
            }
        };
        let budget = Duration::from_secs(15);
        let (_, idle) = timeout(budget, transfer(b"idle", false)).await.unwrap();
        let mut first = Box::pin(transfer(b"archive-1", true));
        let mut queued = Box::pin(transfer(b"archive-2", true));
        let mut reader = Box::pin(transfer(b"reader", false));
        assert!(first.as_mut().now_or_never().is_none());
        assert!(queued.as_mut().now_or_never().is_none());
        assert!(reader.as_mut().now_or_never().is_none());
        let active = 2 - recovery.slots.available_permits();
        let peak = recovery.peak.load(Ordering::Relaxed);
        assert_eq!((active, peak), (2, 2 * UNIT));
        assert!(holder.exchange.admit_reply(true).is_none());
        let (_, (wait, loaded), (archive_wait, completed)) =
            timeout(budget, async { tokio::join!(first, reader, queued) })
                .await
                .unwrap();
        assert!(wait.is_zero() && archive_wait >= idle);
        assert!(idle > Duration::ZERO && loaded <= 2 * idle && completed > loaded);
        assert_eq!(recovery.active_bytes(), 0);
        eprintln!("Archive-yield {name} simulated idle={idle:?} loaded={loaded:?} active={active} peak={peak} archive_queue=1 wait={archive_wait:?} paced=3 refused=1 failed=0 archive_completed=2 last={completed:?}");
    }
}
