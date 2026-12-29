//! Three loopback participants. Only the public fixture is served. The middle
//! participant verifies the signed claim before serving it over a second stack.
use anyhow::{ensure, Result};
use elohim_epr::{
    cid::compute_cid, meaning::Reconciliation, proof::AgentKeypair, Coupling, Epr, EprKind, Reach,
};
use elohim_storage::p2p::epr_atom_protocol::{
    EprAtomCodec, EprAtomProtocol, EprAtomRequest as Request, EprAtomResponse as Response,
};
use elohim_storage::p2p_iroh::{
    parity_harness::TwoNodeFixture, EprAtomBackend, IrohEprAtomClient, IrohEprAtomProtocol,
    EPR_ATOM_ALPN,
};
use futures::StreamExt;
use libp2p::{
    request_response::{Behaviour, Event, Message, ProtocolSupport},
    swarm::SwarmEvent,
    Swarm, SwarmBuilder,
};
use std::{sync::Arc, time::Duration};

use elohim_storage::{
    db::{init_pool_from_dir, run_migrations},
    epr_atom_service::EprAtomService,
    p2p::dedup::DedupLru,
    p2p_iroh::EprAtomServiceBackend,
};

async fn provider_backend(
    dir: &std::path::Path,
    envelope_bytes: Vec<u8>,
) -> Result<EprAtomServiceBackend> {
    let pool = init_pool_from_dir(dir)?;
    run_migrations(&pool).map_err(|e| anyhow::anyhow!("{e}"))?;
    let service = Arc::new(EprAtomService::new(Some(pool), Arc::new(DedupLru::new())));
    let backend = EprAtomServiceBackend::new(service);
    let result = backend.handle(Request::Announce { envelope_bytes }).await;
    ensure!(
        matches!(result, Response::Announced { accepted: true, .. }),
        "ingest failed {result:?}"
    );
    Ok(backend)
}

fn swarm() -> Result<Swarm<Behaviour<EprAtomCodec>>> {
    Ok(SwarmBuilder::with_new_identity()
        .with_tokio()
        .with_tcp(
            Default::default(),
            libp2p::noise::Config::new,
            libp2p::yamux::Config::default,
        )?
        .with_behaviour(|_| {
            Behaviour::with_codec(
                EprAtomCodec,
                [(EprAtomProtocol, ProtocolSupport::Full)],
                Default::default(),
            )
        })?
        .build())
}

async fn fetch(a: &EprAtomServiceBackend, cid: String) -> Result<Vec<u8>> {
    let mut server = swarm()?;
    let mut client = swarm()?;
    let peer = *server.local_peer_id();
    server.listen_on("/ip4/127.0.0.1/tcp/0".parse()?)?;
    let addr = loop {
        if let SwarmEvent::NewListenAddr { address, .. } = server.select_next_some().await {
            break address;
        }
    };
    client.add_peer_address(peer, addr);
    client
        .behaviour_mut()
        .send_request(&peer, Request::Fetch { cid });
    loop {
        tokio::select! {
            event=server.select_next_some()=> if let SwarmEvent::Behaviour(Event::Message{message:Message::Request{request,channel,..},..})=event {
                server.behaviour_mut().send_response(channel,a.handle(request).await).expect("response");
            },
            event=client.select_next_some()=> match event {
                SwarmEvent::Behaviour(Event::Message{message:Message::Response{response:Response::Atom{envelope_bytes},..},..})=>return Ok(envelope_bytes),
                SwarmEvent::Behaviour(Event::OutboundFailure{error,..})=>return Err(error.into()),
                _=>{}
            }
        }
    }
}

#[tokio::test]
async fn meaning_claim_reaches_a_third_reader() -> Result<()> {
    let key = AgentKeypair::from_secret(&[17; 32])?;
    let mut proposal: Reconciliation = serde_json::from_str(include_str!(
        "../../../eprfs/fixtures/meaning-delivery.json"
    ))?;
    // The isolated conductor exercise supplies only two public fixture identities.
    let trial = std::env::var_os("ELOHIM_MEANING_TRIAL").map(std::path::PathBuf::from);
    if let Some(dir) = &trial {
        proposal.collectives =
            serde_json::from_slice(&std::fs::read(dir.join("collectives.json"))?)?;
        ensure!(proposal
            .collectives
            .iter()
            .all(|id| id.starts_with("collective:uhC") && id.len() < 90));
    }
    proposal.compare().map_err(anyhow::Error::msg)?;
    let payload = serde_ipld_dagcbor::to_vec(&proposal)?;
    let claim = Epr::builder()
        .kind(EprKind::Claim)
        .schema_key("meaning@1")
        .schema_ref(elohim_epr::cid::compute_raw_cid(include_bytes!(
            "../../../epr/meaning.schema.json"
        )))
        .reach(Reach::Commons)
        .coupling(Coupling {
            knowledge: Some(compute_cid(&payload)),
            ..Default::default()
        })
        .issued_at(chrono::DateTime::from_timestamp(chrono::Utc::now().timestamp(), 0).unwrap())
        .payload(payload)
        .sign(
            &key,
            elohim_epr::cid::compute_raw_cid(&key.public_key_bytes()),
        )?;
    let cid = claim.envelope.cid.to_string();
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(&claim, &mut bytes)?;
    let verify = |wire: &[u8]| -> Result<Reconciliation> {
        let (received, _) = elohim_storage::p2p::epr_atom_protocol::verify_incoming_epr(wire)?;
        received.verify_with_key(&key.public_key_bytes())?;
        ensure!(received.envelope.cid.to_string() == cid);
        let reading: Reconciliation = serde_ipld_dagcbor::from_slice(&received.payload)?;
        ensure!(
            serde_ipld_dagcbor::to_vec(&reading)? == serde_ipld_dagcbor::to_vec(&proposal)?
                && reading.compare().unwrap().right_only.len() == 1
        );
        Ok(reading)
    };
    let origin = tempfile::tempdir()?;
    let source = provider_backend(origin.path(), bytes.clone()).await?;
    let relay =
        tokio::time::timeout(Duration::from_secs(20), fetch(&source, cid.clone())).await??;
    verify(&relay)?;
    let provider = tempfile::tempdir()?;
    let reader = tempfile::tempdir()?;
    let backend = Arc::new(provider_backend(provider.path(), relay).await?);
    let fixture = TwoNodeFixture::new_asymmetric(
        provider.path(),
        vec![(
            EPR_ATOM_ALPN.to_vec(),
            Box::new(IrohEprAtomProtocol::new(backend)),
        )],
        reader.path(),
        vec![],
    )
    .await?;
    // The reader starts with an empty address book. Its only dial hint is
    // the same signed introduction a native cold start accepts.
    let book = elohim_storage::p2p_iroh::peer_book::IrohPeerBook::new();
    let manifest =
        elohim_storage::p2p::transport_manifest_gossip::TransportManifestAnnouncement::sign(
            &fixture.provider.endpoint().secret_key().to_bytes(),
            fixture
                .provider_addr
                .ip_addrs()
                .map(|addr| addr.to_string())
                .collect(),
            None,
            None,
            None,
            vec!["epr-atom".into()],
            chrono::Utc::now().timestamp_millis(),
        );
    let own = fixture.fetcher.node_id().to_string();
    let introduce =
        |bytes: &[u8]| elohim_storage::p2p_iroh::doorway_bootstrap::introduce(&book, &own, bytes);
    let mut altered = serde_json::to_value(&manifest)?;
    altered["iroh_direct_addrs"] = serde_json::json!(["127.0.0.1:1"]);
    ensure!(introduce(&serde_json::to_vec(&altered)?).is_err() && book.is_empty());
    introduce(&serde_json::to_vec(&manifest)?)?;
    let entry = book
        .get(&fixture.provider.node_id())
        .ok_or_else(|| anyhow::anyhow!("no verified introduction"))?;
    let client = IrohEprAtomClient::new(fixture.fetcher.endpoint());
    let Response::Atom { envelope_bytes } = client
        .request(entry.addr, &Request::Fetch { cid: cid.clone() })
        .await?
    else {
        anyhow::bail!("missing claim")
    };
    let received = verify(&envelope_bytes)?;
    if let Some(dir) = trial {
        let out = std::fs::File::create_new(dir.join("received.json"))?;
        serde_json::to_writer(out, &received)?;
    }
    ensure!(bytes == envelope_bytes);
    fixture.shutdown().await?;
    Ok(())
}
