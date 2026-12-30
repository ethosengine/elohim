//! Blind-restore / Private-recall local prerequisite. Exercise the existing
//! private-replica codec through actual payload tiers. The three directories
//! share one device. They establish neither consent nor site independence.

use bytes::Bytes;
use dryoc::classic::crypto_box::crypto_box_seed_keypair;
use elohim_storage::eprfs_tier::{BlobStoreTier, OpenMode};
use elohim_storage::services::private_replica::{
    encrypt_then_shard, plaintext_cid, reconstruct_then_decrypt, seal_dek, unseal_dek,
};
use eprfs_core::{BlobCid, EprfsError, EprfsStorage, FetchPolicy};
use tempfile::tempdir;

#[tokio::test]
async fn cold_private_recall_after_key_rotation_and_loss_of_one_shard_holder() {
    let plaintext = b"household only: unpublished release notes".repeat(1024);
    let expected = plaintext_cid(&plaintext);

    // Rotation here means a new data key and a new reader key. There is no
    // claim that changing envelopes can revoke access to earlier ciphertext.
    let (previous_pk, previous_sk) = crypto_box_seed_keypair(&[1; 32]);
    let (current_pk, current_sk) = crypto_box_seed_keypair(&[2; 32]);
    let old_envelope = {
        let (old_key, _) = encrypt_then_shard(&plaintext).unwrap();
        seal_dek(&old_key, &previous_pk).unwrap()
    };
    let (envelope, replica) = {
        let (key, replica) = encrypt_then_shard(&plaintext).unwrap();
        (seal_dek(&key, &current_pk).unwrap(), replica)
    };
    assert!(unseal_dek(&envelope, &previous_pk, &previous_sk).is_err());

    let manifest = replica.manifest;
    assert_eq!(manifest.stripes.len(), 1);
    let units = &manifest.stripes[0].shards;
    assert_eq!((manifest.erasure.data, manifest.erasure.parity), (4, 3));
    assert_eq!(units.len(), 7);
    assert_eq!(replica.shards.len(), units.len());
    let archive = tempdir().unwrap();
    let root = |holder: usize| archive.path().join(holder.to_string());
    {
        let hot_root = tempdir().unwrap();
        let hot = BlobStoreTier::dedicated(hot_root.path()).await.unwrap();
        for (unit, shard) in units.iter().zip(replica.shards) {
            let cid = BlobCid::from(unit.cid);
            hot.put_blob_verified(&cid, Bytes::from(shard))
                .await
                .unwrap();
        }
        for (position, unit) in units.iter().enumerate() {
            let dest = root(position % 3);
            let cid = BlobCid::from(unit.cid);
            let held = hot.fetch_blob(&cid, FetchPolicy::LocalOnly).await.unwrap();
            assert!(!held.bytes.windows(32).any(|w| w == &plaintext[..32]));
            {
                let shelf = BlobStoreTier::at(&dest, OpenMode::Shared).await.unwrap();
                // A rejected copy must leave the hot source readable.
                let short = held.bytes.slice(1..);
                assert!(shelf.put_blob_verified(&cid, short).await.is_err());
                let retry = hot.fetch_blob(&cid, FetchPolicy::LocalOnly).await.unwrap();
                shelf.put_blob_verified(&cid, retry.bytes).await.unwrap();
            }
            // Interrupt after publication. Reopen, retry, verify before release.
            let shelf = BlobStoreTier::at(&dest, OpenMode::Shared).await.unwrap();
            shelf
                .put_blob_verified(&cid, held.bytes.clone())
                .await
                .unwrap();
            let copied = shelf
                .fetch_blob(&cid, FetchPolicy::LocalOnly)
                .await
                .unwrap();
            assert_eq!(copied.bytes, held.bytes);
            hot.store().delete(&unit.cid).await.unwrap();
        }
        assert!(hot.store().list_cids().unwrap().is_empty());
    }
    // No writer, hot store or shard buffers survive this point. Lose the
    // largest holder (indices 0, 3 and 6). Both remaining stores are needed.
    std::fs::remove_dir_all(root(0)).unwrap();
    let mut available = vec![None; units.len()];
    for holder in [1, 2] {
        let shelf = BlobStoreTier::at(&root(holder), OpenMode::Shared)
            .await
            .unwrap();
        assert_eq!(shelf.store().list_cids().unwrap().len(), 2);
        for position in (holder..units.len()).step_by(3) {
            let cid = BlobCid::from(units[position].cid);
            let chunk = shelf
                .fetch_blob(&cid, FetchPolicy::LocalOnly)
                .await
                .unwrap();
            available[position] = Some(chunk.bytes.to_vec());
        }
    }
    let stale = unseal_dek(&old_envelope, &previous_pk, &previous_sk).unwrap();
    assert!(reconstruct_then_decrypt(&stale, &manifest, &available).is_err());
    let current = unseal_dek(&envelope, &current_pk, &current_sk).unwrap();
    let restored = reconstruct_then_decrypt(&current, &manifest, &available).unwrap();
    assert_eq!(plaintext_cid(&restored), expected);
    assert_eq!(restored, plaintext);

    // Damage a required parity unit. A cold tier must refuse its bytes and
    // the remaining three units must not yield a partial plaintext.
    let mut damaged = available[4].take().unwrap();
    damaged[0] ^= 1;
    let path = elohim_blob_store::fanout_path(&root(1).join("chunks"), &units[4].cid.to_string());
    std::fs::write(path, damaged).unwrap();
    let shelf = BlobStoreTier::at(&root(1), OpenMode::Shared).await.unwrap();
    let cid = BlobCid::from(units[4].cid);
    assert!(matches!(
        shelf.fetch_blob(&cid, FetchPolicy::LocalOnly).await,
        Err(EprfsError::Corrupt(bad)) if bad == cid
    ));
    assert!(reconstruct_then_decrypt(&current, &manifest, &available).is_err());
}
