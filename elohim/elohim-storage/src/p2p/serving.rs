//! The swarm owns the channels. Workers own bounded capacity until the
//! corresponding transport reports completion or failure.
use super::{
    BlobFetchRequest, BlobFetchResponse, ElohimStorageBehaviour, P2PCommand, P2PNode, ShardRequest,
    ShardResponse,
};
use crate::{services::custody_standing::Requester, shard_service::BUSY};
use libp2p::{
    request_response::{InboundRequestId, ResponseChannel},
    PeerId, Swarm,
};
use std::{collections::HashMap, sync::Mutex};
use tokio::sync::oneshot;

// Request ids are unique within one behaviour only.
#[derive(Hash, PartialEq, Eq)]
pub(super) enum Key {
    Shard(InboundRequestId),
    Blob(InboundRequestId),
}

#[derive(Default)]
pub(super) struct Pending(Mutex<HashMap<Key, oneshot::Sender<()>>>);

impl Pending {
    pub(super) fn finish(&self, key: Key) {
        self.0.lock().unwrap().remove(&key);
    }
}

pub(super) enum Job {
    Shard(ShardRequest, ResponseChannel<ShardResponse>),
    Blob(BlobFetchRequest, ResponseChannel<BlobFetchResponse>),
}

pub enum Reply {
    Shard(ResponseChannel<ShardResponse>, ShardResponse),
    Blob(ResponseChannel<BlobFetchResponse>, BlobFetchResponse),
}

impl Reply {
    pub(super) fn send(self, swarm: &mut Swarm<ElohimStorageBehaviour>) {
        let behaviour = swarm.behaviour_mut();
        match self {
            Self::Shard(ch, r) => {
                if let Err(e) = behaviour.shard_protocol.send_response(ch, r) {
                    tracing::debug!(response = %e.summary(),"shard requester left");
                }
            }
            Self::Blob(ch, r) => {
                if let Err(e) = behaviour.blob_protocol.send_response(ch, r) {
                    tracing::debug!(response = %e.summary(),"blob requester left");
                }
            }
        }
    }
}

impl P2PNode {
    pub(super) async fn serve(&self, peer: PeerId, id: InboundRequestId, job: Job) {
        let service = self.shard_service();
        let (key, payload) = match &job {
            Job::Shard(req, _) => (Key::Shard(id), matches!(req, ShardRequest::Get { .. })),
            Job::Blob(..) => (Key::Blob(id), true),
        };
        let Some(mut permit) = service.admit(payload) else {
            let busy = match job {
                Job::Shard(_, ch) => Reply::Shard(ch, ShardResponse::Error(BUSY.into())),
                Job::Blob(_, ch) => Reply::Blob(ch, BlobFetchResponse::error(BUSY)),
            };
            busy.send(&mut *self.swarm.write().await);
            return;
        };
        let (done, mut cancelled) = oneshot::channel();
        self.replies.0.lock().unwrap().insert(key, done);
        let tx = self.command_tx.clone();
        // bounded-work: acquire before spawn. The request-response behaviour
        // reports timeout/disconnect as InboundFailure, cancelling even a
        // worker waiting for pacing or a full command queue.
        tokio::spawn(async move {
            let work = async {
                let who = Requester::libp2p(peer.to_base58());
                let reply = match job {
                    Job::Shard(req, ch) => Reply::Shard(
                        ch,
                        service.handle_admitted(&who, req, Some(&mut permit)).await,
                    ),
                    Job::Blob(req, ch) => {
                        Reply::Blob(ch, service.whole_reply(&who, req.cid, &mut permit).await)
                    }
                };
                tx.send(P2PCommand::Serve(Box::new(reply))).await
            };
            tokio::select! {
                _ = &mut cancelled => (),
                result = work => if result.is_ok() {
                    let _ = cancelled.await;
                },
            }
            drop(permit);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        blob_store::BlobStore,
        identity::NodeIdentity,
        p2p::{behaviour::ElohimStorageBehaviourEvent as Event, P2PConfig},
        services::pool_reservoir::Policy,
    };
    use futures::StreamExt;
    use libp2p::{
        request_response::{Event::Message, Message::Response},
        swarm::SwarmEvent,
    };
    use std::{sync::Arc, time::Duration};

    #[tokio::test]
    async fn paced_whole_reply_leaves_the_swarm_free_for_control_and_busy_replies() {
        let root = tempfile::tempdir().unwrap();
        let make = |name: &str, store| {
            P2PNode::new(
                NodeIdentity::generate(name.to_owned()).unwrap(),
                P2PConfig {
                    storage_dir: root.path().join(name),
                    enable_mdns: false,
                    ..Default::default()
                },
                store,
            )
        };
        let store = Arc::new(BlobStore::new_memory().with_reservoir(Policy {
            recovery_slots: Some(1),
            upload_bytes_per_second: Some(1),
            ..Default::default()
        }));
        let cid = store.store(&[1; 128]).await.unwrap().cid;
        let provider = make("source", store).await.unwrap();
        let client = make("reader", Arc::new(BlobStore::new_memory()))
            .await
            .unwrap();
        let mut reader = client.swarm.write().await;
        let peer = provider.peer_id();
        let mut commands = provider.command_rx.lock().await;
        let mut source = provider.swarm.write().await;
        source
            .listen_on("/ip4/127.0.0.1/tcp/0".parse().unwrap())
            .unwrap();
        let mut busy = false;
        let mut have = false;
        tokio::time::timeout(Duration::from_secs(10),async {
            while !(busy && have) {
                tokio::select! {
                    event = source.select_next_some() => match event {
                        SwarmEvent::NewListenAddr{address,..} => reader.dial(address).unwrap(),
                        SwarmEvent::Behaviour(event) => {
                            let started = matches!(event,Event::BlobProtocol(Message{..}));
                            drop(source);
                            provider.handle_behaviour_event(event).await;
                            source = provider.swarm.write().await;
                            if started {
                                assert!(provider.shard_service().admit(true).is_none());
                                let protocol = &mut reader.behaviour_mut().shard_protocol;
                                protocol.send_request(peer,ShardRequest::Get{cid});
                                protocol.send_request(peer,ShardRequest::Have{cid});
                            }
                        }
                        _ => (),
                    },
                    Some(cmd) = commands.recv() => provider.handle_command(&mut source,cmd).await,
                    event = reader.select_next_some() => match event {
                        SwarmEvent::ConnectionEstablished{..} => {
                            reader.behaviour_mut().blob_protocol.send_request(peer,BlobFetchRequest{cid});
                        }
                        SwarmEvent::Behaviour(Event::ShardProtocol(Message{message:Response{response,..},..})) => match response {
                            ShardResponse::Error(e) if e == BUSY => busy=true,
                            ShardResponse::Have(true) => have=true,
                            other => panic!("unexpected {}",other.summary()),
                        },
                        SwarmEvent::Behaviour(Event::BlobProtocol(Message{..})) => panic!("upload bypassed pacing"),
                        _ => (),
                    }
                }
            }
        }).await.expect("swarm stalled behind paced upload");
    }

    #[tokio::test]
    async fn shared_byte_budget_is_released_on_cancellation_and_local_reads_bypass_upload_pause() {
        let store = Arc::new(BlobStore::new_memory().with_reservoir(Policy {
            inflight_bytes: Some(6),
            upload_bytes_per_second: Some(0),
            ..Default::default()
        }));
        let cid = store.store(b"123456").await.unwrap().cid;
        let service = crate::shard_service::ShardService::new(store, None);
        let mut first = service.admit(true).unwrap();
        assert!(first.reserve(6));
        let remote = Requester::iroh("archive");
        let request = || ShardRequest::Get { cid };
        assert!(
            matches!(service.handle(&remote,request()).await,ShardResponse::Error(e) if e == BUSY)
        );
        drop(first);
        assert!(
            matches!(service.handle(&remote,request()).await,ShardResponse::Error(e) if e.contains("paused"))
        );
        assert!(
            matches!(service.handle(&Requester::local(),request()).await,ShardResponse::Data(b) if b == b"123456")
        );
    }
}
