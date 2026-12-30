//! Local admission for the storage instance. Waiters share neither replies nor
//! authority. Each reopens the verified unit after the prior writer finishes.
use elohim_epr::address::ByteCid;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, Mutex, Weak,
};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard, Semaphore, SemaphorePermit};

pub(crate) struct Recovery {
    draws: AtomicU32,
    slots: Semaphore,
    background: Semaphore,
    active: Mutex<HashMap<ByteCid, Weak<AsyncMutex<()>>>>,
}

pub(super) struct Admission<'a> {
    _unit: OwnedMutexGuard<()>,
    _slot: SemaphorePermit<'a>,
    _background: Option<SemaphorePermit<'a>>,
}

impl Recovery {
    pub(crate) fn new(limit: usize) -> Self {
        let limit = limit.clamp(1, Semaphore::MAX_PERMITS);
        Self {
            draws: AtomicU32::new(0),
            slots: Semaphore::new(limit),
            // Leave one lane for a draw where the device supports parallelism.
            background: Semaphore::new(limit.saturating_sub(1).max(1)),
            active: Mutex::default(),
        }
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
            // bounded-work: at most the configured slot count plus the last
            // released slot. Cancellation leaves only a weak handle.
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

    #[tokio::test]
    async fn reserves_capacity_for_draws_and_releases_cancelled_waiters() {
        let admission = Recovery::new(2);
        let a = compute_bytes_cid(b"a");
        let b = compute_bytes_cid(b"b");
        let first = admission.admit(a, true).await;
        assert!(admission.admit(b, true).now_or_never().is_none());
        {
            let mut waiter = std::pin::pin!(admission.admit(a, false));
            assert!(waiter.as_mut().now_or_never().is_none());
            assert!(admission.admit(b, false).now_or_never().is_some());
        }
        drop(first);
        assert!(admission.admit(a, true).now_or_never().is_some());
        let one = Recovery::new(1);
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

    #[tokio::test]
    async fn ordered_resume_shares_only_verified_progress_with_background_repair() {
        let publisher = BlobStore::new_memory();
        let left = BlobStore::new_memory();
        let right = BlobStore::new_memory();
        let reader = BlobStore::new_memory();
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
        let responder = tokio::spawn(async move {
            let mut hits = Vec::new();
            while let Some(P2PCommand::FetchBlob {
                cid,
                peer_id,
                reply,
            }) = rx.recv().await
            {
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
        let partial = race_fetch_with_swarm(cid, peers.clone(), &mut conn, fresh, &params).await;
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
        let mut repair_conn = pool.get().unwrap();
        let (repair, read) = tokio::join!(
            background_fetch(cid, peers.clone(), &mut repair_conn, fresh, &params),
            race_fetch_with_swarm(cid, peers, &mut conn, fresh, &params)
        );
        for outcome in [repair, read] {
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
