//! Disposable F3 transport. Only the ephemeral endpoint named in the signed challenge
//! can request records. This process never opens a device's serving store or roster.
use bytes::Bytes;
use eprfs_core::{
    BlobCid, DerivationBasis, DerivationKey, DerivationRecord, EprfsStorage, FetchPolicy, KeyInput,
    MethodDescriptor, Witness,
};
use eprfs_peer::{
    bind, fetch_artifact, key_cid, open_payload_store, put_method_record, FetchBudget, Holder,
    PeerKey, TierAnswer, TierRequest, TIER_ALPN,
};
use eprfs_storage::{put_tier_blob, read_tier_blob, MemoryStorage};
use iroh::{endpoint::Connection, EndpointAddr, EndpointId};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn part_size(size: usize) -> Result<usize> {
    if !(96000..=131072).contains(&size) && !(1200000..=1376256).contains(&size) {
        return Err("outside the two measured pack ranges".into());
    }
    Ok(size.div_ceil(4))
}

#[derive(Serialize, Deserialize)]
struct Part {
    #[serde(skip)]
    chunks: Vec<BlobCid>,
    output: BlobCid,
    manifest: BlobCid,
}
fn method() -> MethodDescriptor {
    MethodDescriptor {
        name: "f3-private-pack".into(),
        tools: Default::default(),
        flags: vec![],
        params: None,
        exec: None,
        step: None,
        embedder: None,
        view: vec![],
        non_path_inputs: Default::default(),
        deterministic: false,
    }
}
fn key(binding: &str, i: usize) -> Result<DerivationKey> {
    Ok(DerivationKey {
        method: method().cid()?,
        input: KeyInput::Raw(BlobCid::compute_bytes(format!("{binding}/{i}").as_bytes())),
    })
}
fn remaining(expiry: u64) -> Result<Duration> {
    let left = Duration::from_secs(expiry)
        .checked_sub(SystemTime::now().duration_since(UNIX_EPOCH)?)
        .ok_or("expired")?;
    if left.as_secs() > 7200 {
        return Err("excessive ttl".into());
    }
    Ok(left)
}
async fn serve(
    conn: Connection,
    store: &MemoryStorage,
    parts: &[Part],
    binding: &str,
) -> Result<()> {
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let mut header = [0; 4];
        recv.read_exact(&mut header).await?;
        let n = u32::from_be_bytes(header) as usize;
        if n > 4096 {
            return Err("request cap".into());
        }
        let mut data = vec![0; n];
        recv.read_exact(&mut data).await?;
        let TierRequest::Record {
            artifact,
            manifest,
            key: Some(requested),
            cid,
        } = serde_ipld_dagcbor::from_slice(&data)?
        else {
            return Err("record required".into());
        };
        let i = parts
            .iter()
            .position(|p| p.output == artifact && p.manifest == manifest)
            .ok_or("unknown record")?;
        let k = key(binding, i)?;
        if requested != key_cid(&k)? {
            return Err("wrong binding".into());
        }
        let cid = cid.unwrap_or(manifest.clone());
        if !parts[i].chunks.contains(&cid) && cid != manifest && cid != k.method {
            return Err("foreign member".into());
        }
        let bytes = store.fetch_blob(&cid, FetchPolicy::LocalOnly).await?.bytes;
        let answer = serde_ipld_dagcbor::to_vec(&TierAnswer::Blob { cid, bytes })?;
        send.write_all(&u32::try_from(answer.len())?.to_be_bytes())
            .await?;
        send.write_all(&answer).await?;
        send.finish()?;
    }
    Ok(())
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if !matches!(
        (args.get(1).map(String::as_str), args.len()),
        (Some("id"), 3) | (Some("serve"), 6) | (Some("fetch"), 9)
    ) {
        return Err("expected id DIR, serve DIR BINDING EXPIRY PEER or fetch DIR BINDING EXPIRY PEER ADDRESS STOP SIZE".into());
    }
    let dir = Path::new(&args[2]);
    let secret = PeerKey::load_or_generate(dir)?;
    if args[1] == "id" {
        println!("{}", secret.node_id());
        return Ok(());
    }
    let binding = &args[3];
    let expiry = args[4].parse()?;
    let remote: EndpointId = args[5].parse()?;
    let ep = bind(&secret, None, vec![TIER_ALPN.to_vec()]).await?;
    if args[1] == "serve" {
        let pack = std::fs::read(dir.join("source.pack"))?;
        let part = part_size(pack.len())?;
        let store = MemoryStorage::default();
        put_method_record(&store, &method()).await?;
        let mut parts = vec![];
        for (i, data) in pack.chunks(part).enumerate() {
            let output = BlobCid::compute_bytes(data);
            let record = DerivationRecord {
                key: key(binding, i)?,
                output: output.clone(),
                computed_by: secret.node_id().to_string(),
                basis: DerivationBasis::Computed,
                deterministic: false,
                witness: Witness::Attestation {
                    epr: format!("f3:{binding}").into(),
                },
            };
            let put = put_tier_blob(&store, record, Bytes::copy_from_slice(data)).await?;
            parts.push(Part {
                output,
                chunks: put.manifest.chunks.into_iter().map(|c| c.cid).collect(),
                manifest: put.manifest_cid,
            });
        }
        let port = ep
            .bound_sockets()
            .into_iter()
            .find(std::net::SocketAddr::is_ipv4)
            .ok_or("no ipv4")?
            .port();
        println!(
            "{}",
            serde_json::json!({"id":secret.node_id().to_string(),"port":port,"parts":parts})
        );
        let _ = tokio::time::timeout(remaining(expiry)?, async {
            while let Some(incoming) = ep.accept().await {
                let Ok(conn) = incoming.await else { continue };
                if conn.remote_id() != remote {
                    continue;
                }
                match tokio::time::timeout(
                    Duration::from_secs(30),
                    serve(conn, &store, &parts, binding),
                )
                .await
                {
                    Ok(Ok(())) => (),
                    Ok(Err(error)) => eprintln!("trial: {error}"),
                    Err(_) => eprintln!("trial: connection timeout"),
                }
            }
        })
        .await;
    } else if args[1] == "fetch" {
        let addr = EndpointAddr::new(remote).with_ip_addr(args[6].parse()?);
        let parts: Vec<Part> = serde_json::from_slice(&std::fs::read(dir.join("parts.json"))?)?;
        if parts.len() != 4 {
            return Err("part count".into());
        }
        let store = open_payload_store(&dir.join("payload"))?;
        let size: usize = args[8].parse()?;
        let part = part_size(size)?;
        let stop: usize = args[7].parse()?;
        let mut pack = vec![];
        for (i, p) in parts.iter().enumerate() {
            let holder = Holder {
                device: remote.to_string(),
                addr: addr.clone(),
                manifest: p.manifest.clone(),
            };
            let key = key(binding, i)?;
            let expected = part.min(size - i * part);
            // Check the signed manifest CID and declared expansion before asking
            // fetch_artifact for payload bytes. It independently verifies that same CID.
            let req = TierRequest::Record {
                artifact: p.output.clone(),
                manifest: p.manifest.clone(),
                key: Some(key_cid(&key)?),
                cid: None,
            };
            let answer = tokio::time::timeout(
                remaining(expiry)?.min(Duration::from_secs(10)),
                eprfs_peer::tier_call(&ep, addr.clone(), req, &Default::default()),
            )
            .await??;
            let TierAnswer::Blob { cid, bytes } = answer else {
                return Err("manifest unavailable".into());
            };
            if cid != p.manifest || bytes.len() > 4096 || !cid.verifies(&bytes) {
                return Err("manifest mismatch".into());
            }
            let manifest: eprfs_storage::TierBlobManifest = serde_ipld_dagcbor::from_slice(&bytes)?;
            if manifest.record.key != key
                || manifest.record.output != p.output
                || manifest.byte_len != expected as u64
                || manifest
                    .chunks
                    .iter()
                    .map(|c| u64::from(c.byte_len))
                    .sum::<u64>()
                    != manifest.byte_len
            {
                return Err("manifest exceeds authorized segment or changes identity".into());
            }
            let budget = FetchBudget {
                total: remaining(expiry)?.min(Duration::from_secs(30)),
                manifest_cap: 4096,
                ..Default::default()
            };
            let fetched = fetch_artifact(&ep, store.as_ref(), &key, &p.output, &[holder], &budget)
                .await
                .map_err(|e| format!("{e:?}"))?;
            let draw = read_tier_blob(store.as_ref(), &p.manifest).await;
            let bytes = draw.bytes().ok_or("incomplete segment")?;
            if bytes.len() != expected || !p.output.verifies(bytes) {
                return Err("invalid segment".into());
            }
            pack.extend_from_slice(bytes);
            println!(
                "{}",
                serde_json::json!({"index":i,"bytes":bytes.len(),"fetched":fetched.bytes_fetched,"resumed":fetched.chunks_resumed,"ms":fetched.elapsed.as_millis()})
            );
            if i + 1 == stop {
                return Ok(());
            }
        }
        remaining(expiry)?;
        std::fs::write(dir.join("received.pack"), pack)?;
    } else {
        return Err("unknown mode".into());
    }
    ep.close().await;
    Ok(())
}
