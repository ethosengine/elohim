//! One fixture principal, three admitted devices. Exercise the byte path independently of
//! any claim about principal diversity or eligibility for graduation.
use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_draw_is_not_custody_and_a_second_custodian_is_not_a_second_builder() {
    let t = three();
    let mut a = real_holder(&t, &t.a, &t.key_a).await;
    let mut b = real_holder(&t, &t.b, &t.key_b).await;
    let key = key_for("restore-after-builder-loss");
    let bytes = artifact_bytes(37, 3 * 1024 * 1024);
    let output = BlobCid::compute_bytes(&bytes);
    let manifest = a.put(&t.a.did, &key, bytes.clone()).await;

    // B has only what it draws from A, including the method needed by a cold reader.
    let authority = eprfs_peer::FetchAuthority::Output {
        cid: output.clone(),
    };
    let draw = eprfs_peer::fetch_authorized_until(
        b._router.endpoint(),
        b.store.as_ref(),
        &authority,
        &output,
        &[a.holder(&t.a.did, &manifest)],
        &budget(),
        Instant::now() + WITHIN,
    )
    .await
    .expect("B draws A's output");
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("installed");
    install_fetched(
        b.store.as_ref(),
        &mut b.flow,
        &draw,
        &context(&t.b.did),
        &installed,
    )
    .await
    .unwrap();
    let events = b.flow.events().unwrap();
    assert_eq!(uses(&b.flow).len(), 1);
    assert!(b.mount.rebuild_from_flow(&events).await.is_empty());
    assert_eq!(b.mount.tracked_manifests(), 0);
    a._router.shutdown().await.unwrap();
    drop(a);

    // The fixture explicitly records B's custody. Keep A's derivation verbatim.
    let copy = put_local_blob(
        b.store.as_ref(),
        &mut b.flow,
        draw.manifest.record.clone(),
        Bytes::from(std::fs::read(installed).unwrap()),
        &context(&t.b.did),
    )
    .await
    .unwrap();
    assert_eq!(copy.manifest_cid, manifest);
    let events = b.flow.events().unwrap();
    assert!(b.mount.rebuild_from_flow(&events).await.is_empty());
    assert_eq!(b.mount.tracked_manifests(), 1);

    let c = fetcher(&t.key_c).await;
    let (_root, cold) = payload();
    let restored = eprfs_peer::fetch_authorized_until(
        &c,
        cold.as_ref(),
        &authority,
        &output,
        &[b.holder(&t.b.did, &manifest)],
        &budget(),
        Instant::now() + WITHIN,
    )
    .await
    .expect("C recovers the release solely from B");
    assert_eq!(restored.manifest_cid, manifest);
    assert_eq!(restored.manifest.record, draw.manifest.record);
    assert_eq!(restored.manifest_from, t.b.did);
    assert_eq!(restored.chunks_resumed, 0);
    assert!(is_held(cold.as_ref(), &key.method).await);
    let dest = dir.path().join("restored");
    install_fetched(
        cold.as_ref(),
        &mut MemoryFlowStore::new(),
        &restored,
        &context(&t.c.did),
        &dest,
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(dest).unwrap(), bytes.as_ref());

    // B did real work serving C. The Use names B, even though A's derivation is unchanged.
    let served = within("B's serve record", b.served.recv()).await.unwrap();
    assert_eq!(served.outcome, DrawOutcome::Completed);
    assert_eq!(served.artifact, output);
    assert_eq!(served.bytes, restored.bytes_fetched);
    let event = served.use_event(&t.b.did, context(&t.b.did).occurred_at);
    assert_eq!(event.action, ReaVerb::Use);
    assert_eq!(event.provider, AgentRef(t.b.did.clone()));
    assert_eq!(event.receiver, AgentRef(t.c.did.clone()));
    assert_eq!(event.resource, *output.as_cid());
    assert!(!slots(&event)
        .iter()
        .any(|slot| slot.starts_with("measure:")));
}
