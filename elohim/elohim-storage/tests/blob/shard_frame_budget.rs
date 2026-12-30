//! Native libp2p regression for the bounded RS shard transfer station.
//!
//! The provider and fetcher are real TCP + Noise + Yamux swarms. Distribution
//! crosses the production `ShardCodec`; the targeted Q4-style read crosses the
//! production `BlobCodec`. No doorway or HTTP path participates.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use elohim_epr::address::{compute_bytes_cid, ByteCid};
use elohim_storage::blob_store::{BlobStore, Exists};
use elohim_storage::p2p::{
    BlobCodec, BlobFetchRequest, BlobFetchResponse, BlobProtocol, ShardCodec, ShardProtocol,
    ShardRequest, ShardResponse, SHARD_TRANSFER_MAX_FRAME_SIZE,
};
use elohim_storage::services::custody_standing::Requester;
use elohim_storage::shard_service::ShardService;
use elohim_storage::sharding::{ShardConfig, ShardEncoder};
use futures::StreamExt;
use libp2p::{
    identity, noise,
    request_response::{self, ProtocolSupport},
    swarm::{NetworkBehaviour, SwarmEvent},
    tcp, yamux, Multiaddr, PeerId, Swarm, SwarmBuilder,
};
use tempfile::tempdir;

const MIB: usize = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(NetworkBehaviour)]
struct TestBehaviour {
    shard: request_response::Behaviour<ShardCodec>,
    blob: request_response::Behaviour<BlobCodec>,
}

fn build_swarm() -> Swarm<TestBehaviour> {
    let key = identity::Keypair::generate_ed25519();
    SwarmBuilder::with_existing_identity(key)
        .with_tokio()
        .with_tcp(
            tcp::Config::default(),
            noise::Config::new,
            yamux::Config::default,
        )
        .expect("tcp transport")
        .with_behaviour(|_| TestBehaviour {
            shard: request_response::Behaviour::with_codec(
                ShardCodec,
                [(ShardProtocol, ProtocolSupport::Full)],
                request_response::Config::default().with_request_timeout(IO_TIMEOUT),
            ),
            blob: request_response::Behaviour::with_codec(
                BlobCodec::default(),
                [(BlobProtocol, ProtocolSupport::Full)],
                request_response::Config::default().with_request_timeout(IO_TIMEOUT),
            ),
        })
        .expect("behaviour")
        .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(120)))
        .build()
}

async fn listen(swarm: &mut Swarm<TestBehaviour>) -> Multiaddr {
    swarm
        .listen_on("/ip4/127.0.0.1/tcp/0".parse().unwrap())
        .expect("listen");
    loop {
        if let SwarmEvent::NewListenAddr { address, .. } = swarm.select_next_some().await {
            return address;
        }
    }
}

async fn await_connection(swarm: &mut Swarm<TestBehaviour>, provider: PeerId) {
    tokio::time::timeout(IO_TIMEOUT, async {
        loop {
            if let SwarmEvent::ConnectionEstablished { peer_id, .. } =
                swarm.select_next_some().await
            {
                if peer_id == provider {
                    return;
                }
            }
        }
    })
    .await
    .expect("libp2p connection timed out");
}

async fn await_shard_response(
    swarm: &mut Swarm<TestBehaviour>,
    request_id: request_response::OutboundRequestId,
) -> ShardResponse {
    tokio::time::timeout(IO_TIMEOUT, async {
        loop {
            match swarm.select_next_some().await {
                SwarmEvent::Behaviour(TestBehaviourEvent::Shard(
                    request_response::Event::Message {
                        message:
                            request_response::Message::Response {
                                request_id: id,
                                response,
                            },
                        ..
                    },
                )) if id == request_id => return response,
                SwarmEvent::Behaviour(TestBehaviourEvent::Shard(
                    request_response::Event::OutboundFailure {
                        request_id: id,
                        error,
                        ..
                    },
                )) if id == request_id => panic!("shard request failed: {error:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("shard response timed out")
}

async fn await_blob_response(
    swarm: &mut Swarm<TestBehaviour>,
    request_id: request_response::OutboundRequestId,
) -> BlobFetchResponse {
    tokio::time::timeout(IO_TIMEOUT, async {
        loop {
            match swarm.select_next_some().await {
                SwarmEvent::Behaviour(TestBehaviourEvent::Blob(
                    request_response::Event::Message {
                        message:
                            request_response::Message::Response {
                                request_id: id,
                                response,
                            },
                        ..
                    },
                )) if id == request_id => return response,
                SwarmEvent::Behaviour(TestBehaviourEvent::Blob(
                    request_response::Event::OutboundFailure {
                        request_id: id,
                        error,
                        ..
                    },
                )) if id == request_id => panic!("blob request failed: {error:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("blob response timed out")
}

fn encoded_rs_shard() -> (ByteCid, Vec<u8>) {
    // 0xff pins the largest per-byte representation in the MessagePack
    // integer-array encoding. A 68 MiB artifact is erasure-coded in stripes of at
    // most 16 MiB (the byte profile's stripe bound), so a full stripe's shard is
    // the largest shard the profile ever puts on the wire.
    let artifact = vec![0xff; 68 * MIB];
    let encoder = ShardEncoder::new(ShardConfig::default());
    let (manifest, stripes) = encoder
        .encode(&artifact, "application/octet-stream", "commons")
        .expect("RS manifest");
    assert_eq!(manifest.erasure.id, "rs-gf8-0x11d-v1");
    assert_eq!((manifest.erasure.data, manifest.erasure.parity), (4, 3));
    assert_eq!(manifest.stripes[0].byte_len as usize, 16 * MIB);
    assert_eq!(manifest.stripes[0].shards.len(), 7);
    assert_eq!(manifest.stripes[0].shards[0].len as usize, 4 * MIB);

    let shard = stripes[0][0].clone();
    let cid = manifest.stripes[0].shards[0].cid;
    assert_eq!(compute_bytes_cid(&shard), cid);
    let frame = rmp_serde::to_vec(&ShardRequest::Push {
        cid,
        data: shard.clone(),
        h_app_id: None,
    })
    .expect("shard wire");
    assert!(frame.len() > 4 * MIB, "the frame carries the whole shard");
    assert!(frame.len() <= SHARD_TRANSFER_MAX_FRAME_SIZE);
    (cid, shard)
}

async fn connected_pair(
    store: Arc<BlobStore>,
) -> Result<(Swarm<TestBehaviour>, PeerId, tokio::task::JoinHandle<()>)> {
    let service = Arc::new(ShardService::new(store.clone(), None));

    let mut provider = build_swarm();
    let provider_id = *provider.local_peer_id();
    let provider_addr = listen(&mut provider).await;
    let provider_task = tokio::spawn(async move {
        loop {
            match provider.select_next_some().await {
                SwarmEvent::Behaviour(TestBehaviourEvent::Shard(
                    request_response::Event::Message {
                        peer,
                        message:
                            request_response::Message::Request {
                                request, channel, ..
                            },
                        ..
                    },
                )) => {
                    let requester = Requester::libp2p(peer.to_string());
                    let response = service.handle(&requester, request).await;
                    let _ = provider
                        .behaviour_mut()
                        .shard
                        .send_response(channel, response);
                }
                SwarmEvent::Behaviour(TestBehaviourEvent::Blob(
                    request_response::Event::Message {
                        peer,
                        message:
                            request_response::Message::Request {
                                request, channel, ..
                            },
                        ..
                    },
                )) => {
                    let requester = Requester::libp2p(peer.to_string());
                    let response = match service
                        .handle(&requester, ShardRequest::Get { cid: request.cid })
                        .await
                    {
                        ShardResponse::Data(bytes) => BlobFetchResponse::found(bytes),
                        ShardResponse::Error(error) => BlobFetchResponse::error(error),
                        _ => BlobFetchResponse::not_found(),
                    };
                    let _ = provider
                        .behaviour_mut()
                        .blob
                        .send_response(channel, response);
                }
                _ => {}
            }
        }
    });

    let mut fetcher = build_swarm();
    fetcher.dial(provider_addr)?;
    await_connection(&mut fetcher, provider_id).await;

    Ok((fetcher, provider_id, provider_task))
}

#[tokio::test]
async fn rs_68_mib_artifact_shard_pushes_and_fetches_over_real_libp2p_codecs() -> Result<()> {
    let (hash, shard) = encoded_rs_shard();
    let provider_dir = tempdir()?;
    let store = Arc::new(BlobStore::new(provider_dir.path().to_path_buf()).await?);
    let (mut fetcher, provider_id, provider_task) = connected_pair(store.clone()).await?;
    let push_id = fetcher.behaviour_mut().shard.send_request(
        &provider_id,
        ShardRequest::Push {
            cid: hash,
            data: shard.clone(),
            h_app_id: None,
        },
    );
    assert!(matches!(
        await_shard_response(&mut fetcher, push_id).await,
        ShardResponse::PushAck
    ));
    assert_eq!(
        store.exists(&hash).await,
        Exists::Verified,
        "PushAck requires stored bytes"
    );

    let get_id = fetcher
        .behaviour_mut()
        .blob
        .send_request(&provider_id, BlobFetchRequest { cid: hash });
    match await_blob_response(&mut fetcher, get_id).await {
        BlobFetchResponse::Found(bytes) => assert_eq!(bytes, shard),
        other => panic!("expected Found, got {other:?}"),
    }

    provider_task.abort();
    Ok(())
}

#[tokio::test]
async fn pool_restores_lost_copy() -> Result<()> {
    workshop_trial(false).await
}

#[tokio::test]
async fn pool_preserves_supplier_floor() -> Result<()> {
    workshop_trial(true).await
}

async fn workshop_trial(constrained: bool) -> Result<()> {
    use chrono::{TimeDelta, Utc};
    use elohim_storage::db::{self, mishpat_commitments, models::NewMishpatCommitment};
    use elohim_storage::services::{
        capacity_reporter::CapacityMeasurement,
        pool_reservoir::{
            Allocation, Authority, Controller, Outcome, Policy, PoolStock, Pressure, Reading,
        },
    };
    let now = Utc::now();
    let expires = now + TimeDelta::minutes(5);
    let payload = vec![27u8; 32 * 1024];
    let size = payload.len() as u64;
    let layout = ShardEncoder::new(ShardConfig::default()).create_manifest(
        &payload,
        "application/octet-stream",
        "commons",
    )?;
    let cid = layout.blob_cid;
    let root = tempdir()?;
    let survivor = Arc::new(BlobStore::new(root.path().join("survivor")).await?);
    let lost = BlobStore::new(root.path().join("lost")).await?;
    for store in [&*survivor, &lost] {
        store.store(&payload).await?;
    }
    let source = Reading::audit("library", "survivor", &survivor, &layout, 0, expires)
        .await
        .unwrap();
    let gone = Reading::audit("library", "lost", &lost, &layout, 0, expires)
        .await
        .unwrap();
    assert_eq!(
        PoolStock::observe("library", cid, 2, &[source, gone], now)
            .unwrap()
            .coverage
            .deficit
            .measure(),
        0
    );
    drop(lost);
    std::fs::remove_dir_all(root.path().join("lost"))?;
    let source = Reading::audit("library", "survivor", &survivor, &layout, 0, expires)
        .await
        .unwrap();
    let before = PoolStock::observe("library", cid, 2, std::slice::from_ref(&source), now).unwrap();
    assert_eq!(before.coverage.deficit.measure(), 1);
    let mut controller =
        Controller::new(size, 85.0, TimeDelta::seconds(10), TimeDelta::minutes(1)).unwrap();
    assert_eq!(
        controller.sample(Some(&before), None, now),
        Pressure::Request
    );
    let request = before.demand(size, now).unwrap();

    // Fixture identities and assent. The active grant is read back from
    // the same projection a node uses, including after the network wait.
    let pool = db::init_pool_from_dir(root.path())?;
    mishpat_commitments::upsert_with_anchor(&mut *pool.get()?,NewMishpatCommitment {
        cid:"fixture-grant".into(), action:"replicates-commons".into(), scope:"replicates-commons".into(),
        provider:"steward".into(),recipient:"library".into(),
        bounds_json:serde_json::json!({"commons_bytes":size,"reach_ceiling":"commons","rate_per_minute":1}).to_string(),
        valid_from:now.to_rfc3339(),valid_until:expires.to_rfc3339(),revoked_at:None,state:"active".into(),dht_anchor_hash:Some("fixture-anchor".into())
    })?;
    let (mut fetcher, provider_id, task) = connected_pair(survivor).await?;
    let device = fetcher.local_peer_id().to_string();
    let policy = Policy {
        storage_level: 3,
        allocations: vec![Allocation {
            device: device.clone(),
            supplier: "workshop".into(),
            recipient: "library".into(),
            commitment: "fixture-grant".into(),
            object: cid.to_string(),
            bytes: size,
        }],
        ..Default::default()
    };
    let workshop = BlobStore::new(root.path().join("workshop"))
        .await?
        .with_reservoir(policy.clone());
    let reserve = size * 2;
    let free = reserve + size - u64::from(constrained);
    let measure = |used| {
        policy.bands(
            &CapacityMeasurement {
                free_bytes: free - used,
                total_bytes: size * 16,
                used_bytes: used,
                stewarded_bytes: used,
            },
            3,
            0,
        )
    };
    let resolve = |used| {
        Some(Authority {
            device: device.clone(),
            provider: "steward".into(),
            supplier: "workshop".into(),
            recipient: "library".into(),
            pledge: mishpat_commitments::get_by_cid(&mut *pool.get().ok()?, "fixture-grant")
                .ok()??,
            bands: measure(used),
            reserve,
            expires,
        })
    };
    let mut received = 0;
    let outcome = workshop
        .restore_public(
            &request,
            || resolve(0),
            || async {
                assert!(!constrained, "refusal must precede network I/O");
                let id = fetcher
                    .behaviour_mut()
                    .blob
                    .send_request(&provider_id, BlobFetchRequest { cid });
                let BlobFetchResponse::Found(bytes) = await_blob_response(&mut fetcher, id).await
                else {
                    return None;
                };
                received = bytes.len() as u64;
                Some(bytes)
            },
        )
        .await;
    task.abort();
    let verified = workshop
        .get(&cid)
        .await
        .is_ok_and(|b| compute_bytes_cid(&b) == cid && b[..] == payload);
    let used = workshop.size(&cid).await.unwrap_or(0);
    let remaining = measure(used).headroom;
    let copy = Reading::audit("library", "workshop", &workshop, &layout, 0, expires)
        .await
        .unwrap();
    let after = PoolStock::observe("library", cid, 2, &[source, copy], Utc::now()).unwrap();
    let missing = after.coverage.deficit.measure();
    assert!(remaining >= reserve);
    assert!(
        after.demand(size, expires).is_none(),
        "partitioned evidence must expire"
    );
    if constrained {
        assert_eq!(outcome, Outcome::Intent);
        assert_eq!((received, used, missing, verified), (0, 0, 1, false));
    } else {
        assert_eq!(outcome, Outcome::Restored);
        assert_eq!((received, used, missing, verified), (size, size, 0, true));
        assert_eq!(
            workshop
                .restore_public(
                    &request,
                    || resolve(used),
                    || async { panic!("replayed network transfer") }
                )
                .await,
            Outcome::AlreadyHeld
        );
        assert_eq!(workshop.size(&cid).await?, size);
    }
    println!(
        "pool-evidence {}",
        serde_json::json!({
            "beforeMissing":before.coverage.deficit.measure(),"missing":missing,"receivedBytes":received,
            "storedBytes":used,"verified":verified,"remainingBytes":remaining,"reserveBytes":reserve,
            "outcome":format!("{outcome:?}")
        })
    );
    Ok(())
}
