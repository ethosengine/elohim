//! Race holders within the width already reserved by the caller. A second
//! transport to one holder is a fallback, never another parallel candidate.
use super::{
    enrich_candidates, plan_race_legs, ByteCid, DeliveryWindow, FetchBudget, FetchCandidate,
    FetchOutcome, RaceLegs,
};
use crate::p2p::{
    blob_fetch::{race_planned, PathAttempt},
    transport_paths::{global, OpClass, Route, Transport},
    P2PCommand,
};
use crate::p2p_iroh::{IrohBlobFetchError, IrohFetchLeg};
use futures::{stream, StreamExt};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tracing::warn;

struct Holder {
    candidate: FetchCandidate,
    connected: bool,
}

// A book entry can be reached under a peer id, agent hint or node id.
// Coalesce aliases for scheduling only. Prefer a connected inventory label
// so combining the paths cannot discard a usable libp2p fallback.
fn holders(
    candidates: Vec<FetchCandidate>,
    is_connected: &impl Fn(&str) -> bool,
    width: usize,
    budget: &FetchBudget,
    window: &DeliveryWindow,
) -> Vec<Holder> {
    let mut labels = HashSet::new();
    let mut nodes = HashMap::new();
    let mut unique: Vec<Holder> = Vec::new();
    for candidate in candidates {
        if !labels.insert(candidate.peer_id.clone()) {
            continue;
        }
        let connected = is_connected(&candidate.peer_id);
        if let Some(addr) = &candidate.iroh_addr {
            let position = *nodes.entry(addr.id).or_insert(unique.len());
            if let Some(prior) = unique.get_mut(position) {
                if connected && !prior.connected {
                    *prior = Holder {
                        candidate,
                        connected,
                    };
                }
                continue;
            }
        } else if !connected {
            continue;
        }
        unique.push(Holder {
            candidate,
            connected,
        });
    }
    // Preserve the rotated iroh batch, including iroh-only holders.
    // Rank connected peers inside their existing retry budget.
    let limit = width.saturating_mul(budget.retries.max(1));
    let mut remaining = width;
    let mut order = Vec::new();
    let mut targets = HashMap::new();
    let mut connected = Vec::new();
    for mut holder in unique {
        if holder.candidate.iroh_addr.is_some() {
            if remaining == 0 {
                holder.candidate.iroh_addr = None;
            } else {
                remaining -= 1;
            }
        }
        let label = holder.candidate.peer_id.clone();
        if holder.connected && connected.len() < limit {
            connected.push(label.clone());
            order.push(None);
        } else if holder.candidate.iroh_addr.is_some() {
            holder.connected = false;
            order.push(Some(label.clone()));
        } else {
            continue;
        }
        targets.insert(label, holder);
    }
    window.order_batches(&mut connected, limit);
    let mut ranked = connected.into_iter();
    order
        .into_iter()
        .filter_map(|label| {
            let next = label.or_else(|| ranked.next())?;
            targets.remove(&next)
        })
        .collect()
}

pub(super) async fn race_holders(
    leg: &IrohFetchLeg,
    cid: &ByteCid,
    candidates: Vec<String>,
    cmd_tx: &mpsc::Sender<P2PCommand>,
    is_connected: &(impl Fn(&str) -> bool + Sync),
    parallelism: usize,
    window: &DeliveryWindow,
) -> FetchOutcome {
    let budget = FetchBudget::for_stall(window.longest());
    let width = parallelism.max(1);
    let enriched = enrich_candidates(&candidates, &leg.book().snapshot(None));
    if !enriched.iter().any(|c| c.iroh_addr.is_some()) {
        return race_planned(
            cid,
            candidates,
            cmd_tx,
            is_connected,
            width,
            &budget,
            window,
        )
        .await;
    }
    let targets = holders(enriched, is_connected, width, &budget, window);
    let race = race_targets(targets, width, |holder| async move {
        let FetchCandidate { peer_id, iroh_addr } = holder.candidate;
        let eligible: &[Transport] = match plan_race_legs(
            usize::from(iroh_addr.is_some()),
            usize::from(holder.connected),
        ) {
            RaceLegs::Both => &[Transport::Libp2p, Transport::Iroh],
            RaceLegs::Libp2pOnly => &[Transport::Libp2p],
            RaceLegs::IrohOnly => &[Transport::Iroh],
        };
        let Route::Single(first) = global().route(&peer_id, eligible, OpClass::Bulk) else {
            return FetchOutcome::NoCandidates;
        };
        let alternate = eligible.iter().copied().find(|t| *t != first);
        try_paths(first, alternate, |transport| {
            let peer_id = &peer_id;
            let iroh_addr = &iroh_addr;
            async move {
                match transport {
                    Transport::Libp2p => {
                        race_planned(
                            cid,
                            vec![peer_id.clone()],
                            cmd_tx,
                            |_| true,
                            1,
                            &budget,
                            window,
                        )
                        .await
                    }
                    Transport::Iroh => {
                        let addr = iroh_addr.as_ref().expect("eligible iroh route");
                        let stall = window.for_path(peer_id, transport);
                        fetch_iroh(leg, *cid, peer_id, addr.clone(), stall, alternate.is_some())
                            .await
                    }
                }
            }
        })
        .await
    });
    tokio::time::timeout(budget.total_deadline, race)
        .await
        .unwrap_or(FetchOutcome::BudgetExhausted)
}

async fn try_paths<F, Fut>(first: Transport, alternate: Option<Transport>, fetch: F) -> FetchOutcome
where
    F: Fn(Transport) -> Fut,
    Fut: std::future::Future<Output = FetchOutcome>,
{
    let outcome = fetch(first).await;
    // Busy describes shared device capacity, not a path failure. Let
    // another holder serve, or defer to the caller's next recovery round.
    if let Some(other) = alternate {
        if matches!(
            outcome,
            FetchOutcome::Miss | FetchOutcome::NoCandidates | FetchOutcome::BudgetExhausted
        ) {
            global().note_fallback(other, OpClass::Bulk);
            return fetch(other).await;
        }
    }
    outcome
}

async fn race_targets<F, Fut>(targets: Vec<Holder>, width: usize, fetch: F) -> FetchOutcome
where
    F: FnMut(Holder) -> Fut,
    Fut: std::future::Future<Output = FetchOutcome>,
{
    let mut active = stream::iter(targets).map(fetch).buffer_unordered(width);
    let mut fallback = FetchOutcome::Miss;
    // Verified bytes from another holder beat a manifest. A manifest is
    // still useful if no holder has the whole object.
    while let Some(outcome) = active.next().await {
        match outcome {
            hit @ FetchOutcome::Hit { .. } => return hit,
            manifest @ FetchOutcome::Manifest { .. }
                if !matches!(fallback, FetchOutcome::Manifest { .. }) =>
            {
                fallback = manifest
            }
            FetchOutcome::Busy if matches!(fallback, FetchOutcome::Miss) => {
                fallback = FetchOutcome::Busy
            }
            _ => {}
        }
    }
    fallback
}

async fn fetch_iroh(
    leg: &IrohFetchLeg,
    wire: ByteCid,
    peer_id: &str,
    addr: iroh::EndpointAddr,
    per_peer_timeout: Duration,
    dual: bool,
) -> FetchOutcome {
    // Preserve the relay allowance for iroh-only paths. With a fallback,
    // give a stalled path its own delivery window before switching.
    let iroh_timeout = if dual {
        per_peer_timeout
    } else {
        per_peer_timeout.max(Duration::from_secs(60))
    };
    let started = Instant::now();
    let result = {
        let _attempt = PathAttempt::start(wire, peer_id, "iroh");
        tokio::time::timeout(iroh_timeout, leg.fetch(addr.clone(), &wire)).await
    };
    match result {
        Ok(Err(IrohBlobFetchError::Transport(msg))) if msg == crate::shard_service::BUSY => {
            crate::metrics::inc_iroh_blob_fetch("busy");
            global().record(peer_id, Transport::Iroh, OpClass::Bulk, None, false, true);
            FetchOutcome::Busy
        }
        Err(_) => {
            crate::metrics::inc_iroh_blob_fetch("timeout");
            global().record(
                peer_id,
                Transport::Iroh,
                OpClass::Bulk,
                Some(started.elapsed()),
                false,
                false,
            );
            tracing::warn!(
                target: "elohim_storage::blob_fetch",
                blob_cid = %wire,
                source_peer = %peer_id,
                transport = "iroh",
                after_s = started.elapsed().as_secs(),
                "iroh blob fetch timed out"
            );
            FetchOutcome::Miss
        }
        Ok(Err(IrohBlobFetchError::NotFound(_))) => {
            crate::metrics::inc_iroh_blob_fetch("not_found");
            global().record(
                peer_id,
                Transport::Iroh,
                OpClass::Bulk,
                Some(started.elapsed()),
                true,
                false,
            );
            // Composite pivot (parity with the libp2p leg): an honest
            // whole-bytes miss may still be a peer holding the blob as
            // RS shards — ask for the manifest over the same ALPN.
            let req = crate::p2p::shard_protocol::ShardRequest::GetManifest { cid: wire };
            let client = crate::p2p_iroh::IrohShardClient::new(leg.endpoint());
            match tokio::time::timeout(per_peer_timeout, client.request(addr, &req)).await {
                Ok(Ok(crate::p2p::shard_protocol::ShardResponse::Manifest(manifest)))
                    if manifest.blob_cid == wire
                        && FetchBudget::for_stall(per_peer_timeout).admits_manifest(&manifest)
                        && manifest.validate().is_ok() =>
                {
                    tracing::debug!(
                        target: "recovery::transport",
                        blob_cid = %wire,
                        source_peer = %peer_id,
                        transport = "iroh",
                        units = manifest.custody_units().len(),
                        "peer answered with a shard manifest instead of bytes"
                    );
                    FetchOutcome::Manifest {
                        manifest,
                        source_peer: peer_id.to_owned(),
                    }
                }
                _ => FetchOutcome::Miss,
            }
        }
        Ok(Err(e)) => {
            crate::metrics::inc_iroh_blob_fetch(e.metric_result());
            global().record(
                peer_id,
                Transport::Iroh,
                OpClass::Bulk,
                Some(started.elapsed()),
                false,
                false,
            );
            tracing::warn!(
                target: "elohim_storage::blob_fetch",
                blob_cid = %wire,
                source_peer = %peer_id,
                transport = "iroh",
                after_ms = started.elapsed().as_millis() as u64,
                error = %e,
                "iroh blob fetch failed"
            );
            FetchOutcome::Miss
        }
        Ok(Ok(bytes)) => {
            // Verify parity: the SAME predicate the libp2p leg
            // applies to its reply (`blob_fetch::verify_fetched_bytes`
            // on the requested address). Unverified iroh bytes are
            // discarded here and never reach persistence.
            if crate::p2p::blob_fetch::verify_fetched_bytes(&bytes, &wire) {
                crate::metrics::inc_iroh_blob_fetch("ok");
                global().record(
                    peer_id,
                    Transport::Iroh,
                    OpClass::Bulk,
                    Some(started.elapsed()),
                    true,
                    false,
                );
                global().delivered(peer_id, Transport::Iroh, bytes.len(), started.elapsed());
                tracing::debug!(
                    target: "recovery::transport",
                    blob_cid = %wire,
                    // The book label can be a libp2p ID or agent CID even
                    // on an iroh-only reader. Also name the endpoint dialed.
                    source_peer = %peer_id,
                    source_node = %addr.id,
                    transport = "iroh",
                    "share-blob received"
                );
                FetchOutcome::Hit {
                    bytes,
                    source_peer: peer_id.to_owned(),
                }
            } else {
                tracing::warn!(
                    target: "elohim_storage::blob_fetch",
                    blob_cid = %wire,
                    source_peer = %peer_id,
                    transport = "iroh",
                    bytes = bytes.len(),
                    "iroh blob fetch: bytes do not hash to the requested address"
                );
                crate::metrics::inc_iroh_blob_fetch("verify_failed");
                crate::metrics::add_blob_fetch_wasted_bytes("hash_failure", bytes.len());
                global().record(
                    peer_id,
                    Transport::Iroh,
                    OpClass::Bulk,
                    Some(started.elapsed()),
                    false,
                    false,
                );
                warn!(
                    target: "elohim_storage::blob_swarm",
                    blob_cid = %wire,
                    source_peer = %peer_id,
                    "T2: iroh-served bytes failed hash verification — discarded"
                );
                FetchOutcome::Miss
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::FutureExt;
    use std::cell::{Cell, RefCell};

    fn candidate(label: &str, addr: Option<iroh::EndpointAddr>) -> FetchCandidate {
        FetchCandidate {
            peer_id: label.to_owned(),
            iroh_addr: addr,
        }
    }

    fn endpoint() -> iroh::EndpointAddr {
        iroh::EndpointAddr::new(iroh::SecretKey::generate().public())
    }

    fn targets(items: Vec<FetchCandidate>, width: usize) -> Vec<Holder> {
        let stall = Duration::from_secs(1);
        holders(
            items,
            &|id| id.starts_with("connected"),
            width,
            &FetchBudget::for_stall(stall),
            &DeliveryWindow::fixed(stall),
        )
    }

    #[test]
    fn aliases_take_one_slot_and_retain_both_routes() {
        let addr = endpoint();
        let planned = targets(
            vec![
                candidate("agent", Some(addr.clone())),
                candidate("connected-a", Some(addr.clone())),
                candidate("connected-a", Some(addr)),
                candidate("iroh-only", Some(endpoint())),
                candidate("offline", None),
                candidate("connected-b", None),
            ],
            2,
        );
        assert_eq!(planned.len(), 3);
        assert_eq!(planned[0].candidate.peer_id, "connected-a");
        assert!(planned[0].connected && planned[0].candidate.iroh_addr.is_some());
        assert!(!planned[1].connected && planned[1].candidate.iroh_addr.is_some());
        assert!(planned[2].connected && planned[2].candidate.iroh_addr.is_none());
    }

    #[tokio::test]
    async fn no_second_path_until_the_first_finishes_and_busy_does_not_redial() {
        for (first, other) in [
            (Transport::Iroh, Transport::Libp2p),
            (Transport::Libp2p, Transport::Iroh),
        ] {
            let calls = RefCell::new(Vec::new());
            let ready = tokio::sync::Notify::new();
            let mut delayed = std::pin::pin!(try_paths(first, Some(other), |path| {
                calls.borrow_mut().push(path);
                let ready = &ready;
                async move {
                    if path == first {
                        ready.notified().await;
                        return FetchOutcome::Miss;
                    }
                    FetchOutcome::Hit {
                        bytes: vec![7],
                        source_peer: "holder".into(),
                    }
                }
            }));
            assert!(delayed.as_mut().now_or_never().is_none());
            assert_eq!(*calls.borrow(), [first]);
            ready.notify_one();
            assert!(matches!(delayed.await, FetchOutcome::Hit { .. }));
            assert_eq!(*calls.borrow(), [first, other]);
            let busy = try_paths(first, Some(other), |path| async move {
                assert_eq!(path, first);
                FetchOutcome::Busy
            })
            .await;
            assert!(matches!(busy, FetchOutcome::Busy));
        }
    }

    #[tokio::test]
    async fn a_stalled_request_releases_its_waiter_before_fallback() {
        let (tx, rx) = mpsc::channel::<P2PCommand>(1);
        let peer = libp2p::PeerId::from(libp2p::identity::Keypair::generate_ed25519().public())
            .to_string();
        let cid = elohim_epr::address::compute_bytes_cid(b"held");
        let stall = Duration::from_millis(25);
        let first = Transport::Libp2p;
        let rx = RefCell::new(rx);
        let fetch = try_paths(first, Some(Transport::Iroh), |path| {
            let peer = peer.clone();
            let tx = &tx;
            let rx = &rx;
            async move {
                if path == first {
                    return crate::p2p::blob_fetch::race_fetch(
                        &cid,
                        vec![peer],
                        tx,
                        |_| true,
                        1,
                        stall,
                    )
                    .await;
                }
                let P2PCommand::FetchBlob { reply, .. } = rx.borrow_mut().try_recv().unwrap()
                else {
                    panic!("expected a blob fetch");
                };
                assert!(reply.is_closed());
                FetchOutcome::Hit {
                    bytes: b"held".to_vec(),
                    source_peer: peer,
                }
            }
        });
        let outcome = fetch.await;
        assert!(matches!(outcome, FetchOutcome::Hit { .. }));
    }

    #[tokio::test]
    async fn mixed_holders_share_a_single_width_and_a_winner_cancels_losers() {
        let planned = targets(
            vec![
                candidate("connected-a", Some(endpoint())),
                candidate("iroh-only", Some(endpoint())),
                candidate("connected-b", None),
            ],
            2,
        );
        let started = Cell::new(0);
        let slots = tokio::sync::Semaphore::new(2);
        let ready = tokio::sync::Notify::new();
        let mut race = std::pin::pin!(race_targets(planned, 2, |holder| {
            started.set(started.get() + 1);
            let permit = slots.try_acquire().unwrap();
            let ready = &ready;
            async move {
                let _permit = permit;
                if holder.connected {
                    return std::future::pending().await;
                }
                ready.notified().await;
                FetchOutcome::Hit {
                    bytes: vec![1],
                    source_peer: holder.candidate.peer_id,
                }
            }
        }));
        assert!(race.as_mut().now_or_never().is_none());
        assert_eq!(started.get(), 2);
        assert_eq!(slots.available_permits(), 0);
        ready.notify_one();
        assert!(matches!(race.await, FetchOutcome::Hit { .. }));
        assert_eq!(slots.available_permits(), 2);
        assert_eq!(started.get(), 2);
    }
}
