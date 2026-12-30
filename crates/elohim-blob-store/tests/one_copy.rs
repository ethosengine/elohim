//! One physical copy per byte CID on owner and shared stores (artifact-store E4, review rounds
//! 1 and 2).
//!
//! A byte CID can reach the store two ways: as a standalone object and as one chunk of a larger
//! payload. On an owner or shared store its bytes live once, at `chunks/<cid>`, either way (see
//! `tests/canonical.rs` for the rule itself and its races). These tests put the same chunk both
//! ways, in both orders, and follow reads, presence, listing and deletion. The unlocked store
//! keeps the legacy representation (`canonical::the_unlocked_store_keeps_the_legacy_representation`).

use std::path::Path;

use elohim_blob_store::{BlobStore, Exists};
use elohim_epr::address::{compute_bytes_cid, ByteCid};
use elohim_epr::profile::{chunk_bytes, ValidatedProfile};

fn bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut out = Vec::with_capacity(len + 8);
    while out.len() < len {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        out.extend_from_slice(&state.wrapping_mul(0x2545_F491_4F6C_DD1D).to_le_bytes());
    }
    out.truncate(len);
    out
}

fn private_root() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    dir
}

/// How many files under `root/blobs` and `root/chunks` hold exactly the bytes `cid` names.
fn copies(root: &Path, cid: &ByteCid) -> usize {
    ["blobs", "chunks"]
        .iter()
        .map(|area| elohim_blob_store::fanout_path(&root.join(area), &cid.to_string()))
        .filter(|path| std::fs::read(path).is_ok_and(|held| &compute_bytes_cid(&held) == cid))
        .count()
}

/// A multi-chunk payload and its first chunk's bytes.
fn payload_and_chunk() -> (Vec<u8>, Vec<u8>) {
    let payload = bytes(31, 9 * 1024 * 1024);
    let cuts = chunk_bytes(&ValidatedProfile::EPOCH_0, &payload);
    assert!(cuts.len() > 1, "the fixture is multi-chunk");
    let (offset, len) = cuts[0];
    let chunk = payload[offset..offset + len].to_vec();
    (payload, chunk)
}

#[tokio::test]
async fn a_chunk_stored_standalone_after_its_payload_is_not_held_twice() {
    {
        let dir = private_root();
        let store = BlobStore::open_owner(dir.path()).await.unwrap();
        let (payload, chunk) = payload_and_chunk();
        let whole = store.store(&payload).await.unwrap();
        let standalone = store.store(&chunk).await.unwrap();
        let cid = compute_bytes_cid(&chunk);
        assert_eq!(standalone.cid, cid);
        assert_eq!(copies(dir.path(), &cid), 1, "one physical copy");

        // Both read whole, verify, and are listed.
        assert_eq!(&store.get(&cid).await.unwrap()[..], &chunk[..]);
        assert_eq!(&store.get_chunk(&cid).await.unwrap()[..], &chunk[..]);
        assert_eq!(store.size(&cid).await.unwrap(), chunk.len() as u64);
        assert_eq!(store.exists(&cid).await, Exists::Verified);
        assert!(store.present(&cid).await);
        assert_eq!(&store.get(&whole.cid).await.unwrap()[..], &payload[..]);
        let listed = store.list_cids().unwrap();
        assert!(listed.contains(&cid) && listed.contains(&whole.cid));
        assert!(store.store(&chunk).await.unwrap().already_existed);

        // Deleting the payload keeps the bytes the standalone object still names...
        store.delete(&whole.cid).await.unwrap();
        assert_eq!(&store.get(&cid).await.unwrap()[..], &chunk[..]);
        assert_eq!(copies(dir.path(), &cid), 1);
        // ...and deleting the standalone object then collects them.
        store.delete(&cid).await.unwrap();
        assert_eq!(store.exists(&cid).await, Exists::Absent);
        assert_eq!(copies(dir.path(), &cid), 0);
    }
}

#[tokio::test]
async fn a_payload_stored_after_its_chunk_reuses_the_standalone_copy() {
    {
        let dir = private_root();
        let store = BlobStore::open_owner(dir.path()).await.unwrap();
        let (payload, chunk) = payload_and_chunk();
        let cid = compute_bytes_cid(&chunk);
        store.store(&chunk).await.unwrap();
        let whole = store.store(&payload).await.unwrap();
        assert_eq!(copies(dir.path(), &cid), 1, "one physical copy");

        assert_eq!(&store.get(&whole.cid).await.unwrap()[..], &payload[..]);
        assert_eq!(store.exists(&whole.cid).await, Exists::Verified);
        assert!(store.present(&whole.cid).await);
        assert_eq!(&store.get(&cid).await.unwrap()[..], &chunk[..]);
        assert!(store.list_units().unwrap().contains(&cid));
        // A streamed store of the payload reuses it too.
        let streamed = store
            .store_stream(std::io::Cursor::new(payload.clone()))
            .await
            .unwrap();
        assert!(streamed.already_existed);
        assert_eq!(copies(dir.path(), &cid), 1);

        // Deleting the standalone object keeps the bytes the payload still names...
        store.delete(&cid).await.unwrap();
        assert!(!store.list_cids().unwrap().contains(&cid));
        assert_eq!(&store.get(&whole.cid).await.unwrap()[..], &payload[..]);
        assert_eq!(store.exists(&whole.cid).await, Exists::Verified);
        assert_eq!(copies(dir.path(), &cid), 1);
        // ...and deleting the payload then collects them.
        store.delete(&whole.cid).await.unwrap();
        assert_eq!(copies(dir.path(), &cid), 0);
        assert_eq!(store.stats().total_blobs, 0);
    }
}

#[tokio::test]
async fn a_standalone_copy_a_payload_reuses_is_verified_when_the_payload_is_read() {
    let dir = private_root();
    let store = BlobStore::open_owner(dir.path()).await.unwrap();
    let (payload, chunk) = payload_and_chunk();
    let cid = compute_bytes_cid(&chunk);
    store.store(&chunk).await.unwrap();
    let whole = store.store(&payload).await.unwrap();
    // Spoil the one copy (same length): the payload that reuses it no longer verifies.
    let path = elohim_blob_store::fanout_path(&dir.path().join("chunks"), &cid.to_string());
    let mut held = std::fs::read(&path).unwrap();
    held[0] ^= 0x01;
    std::fs::write(&path, held).unwrap();
    assert!(store.get(&whole.cid).await.is_err());
    assert_ne!(store.exists(&whole.cid).await, Exists::Verified);
    // Fresh bytes heal both.
    store.store(&payload).await.unwrap();
    assert_eq!(&store.get(&whole.cid).await.unwrap()[..], &payload[..]);
}

/// A storage-tier rehearsal, with no controller, network or independent-custody claim.
/// The live reader must survive an interrupted copy. The cold reader must work
/// without the live root, and must refuse damage even after a successful recall.
#[tokio::test]
async fn a_reopened_shelf_recalls_the_same_chunks_without_the_source() {
    use std::io::Cursor;
    use tokio::io::AsyncReadExt;

    let live_root = private_root();
    let shelf_root = private_root();
    let live = BlobStore::open_owner(live_root.path()).await.unwrap();
    let shelf = BlobStore::open_shared(shelf_root.path()).await.unwrap();
    let (payload, first) = payload_and_chunk();
    let original = live.store(&payload).await.unwrap();

    // An input stream that fails after a complete chunk must never publish
    // the original CID or silently treat the interruption as EOF.
    struct Interrupted;
    impl tokio::io::AsyncRead for Interrupted {
        fn poll_read(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            _: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Err(std::io::Error::other("interrupted copy")))
        }
    }
    let broken = Cursor::new(payload[..payload.len() - 1].to_vec()).chain(Interrupted);
    assert!(shelf.store_stream(broken).await.is_err());
    assert_eq!(shelf.exists(&original.cid).await, Exists::Absent);
    assert_eq!(live.exists(&original.cid).await, Exists::Verified);

    let copy = shelf
        .store_stream(Cursor::new(live.get(&original.cid).await.unwrap()))
        .await
        .unwrap();
    assert_eq!(copy.cid, original.cid);
    assert_eq!(copy.chunks, original.chunks);
    assert_eq!(shelf.exists(&copy.cid).await, Exists::Verified);
    drop(shelf);
    drop(live);
    live_root.close().unwrap();

    let reader = BlobStore::open_shared(shelf_root.path()).await.unwrap();
    assert_eq!(reader.get(&original.cid).await.unwrap().as_ref(), payload);
    let chunk = compute_bytes_cid(&first);
    let path =
        elohim_blob_store::fanout_path(&shelf_root.path().join("chunks"), &chunk.to_string());
    std::fs::write(path, vec![0; first.len()]).unwrap();
    assert!(reader.get(&original.cid).await.is_err());
    assert_eq!(reader.exists(&original.cid).await, Exists::Corrupt);
}

/// A single bad unit invalidates two advertised objects. Repairing the unit
/// does not certify either whole object until it has been checked again.
#[tokio::test]
async fn a_failed_middle_chunk_withdraws_every_dependent_offer() {
    let live = private_root();
    let backup = private_root();
    let store = BlobStore::open_owner(live.path()).await.unwrap();
    let peer = BlobStore::open_shared(backup.path()).await.unwrap();
    let data = bytes(47, 9 * 1024 * 1024);
    let mut other = data.clone();
    other.push(1);
    let a = store.store(&data).await.unwrap();
    let b = store.store(&other).await.unwrap();
    let spare = store.store(b"unrelated").await.unwrap();
    let unit = a.chunks[1].cid;
    assert!(a.chunks.len() > 2 && b.chunks.len() > 2);
    assert_eq!(unit, b.chunks[1].cid);
    assert_eq!(peer.store(&data).await.unwrap().cid, a.cid);
    let before = store.list_servable().unwrap();
    for cid in [a.cid, b.cid, unit, spare.cid] {
        assert!(before.contains(&cid));
    }

    let path = elohim_blob_store::fanout_path(&live.path().join("chunks"), &unit.to_string());
    let mut damaged = std::fs::read(&path).unwrap();
    damaged[0] ^= 1;
    std::fs::write(&path, damaged).unwrap();
    assert!(store.get_chunk(&unit).await.is_err());
    let offers = store.list_servable().unwrap();
    assert!(!offers.contains(&unit));
    assert!(!offers.contains(&a.cid), "first payload still advertised");
    assert!(!offers.contains(&b.cid), "second payload still advertised");
    assert!(offers.contains(&spare.cid));

    let verified = peer.get_chunk(&unit).await.unwrap();
    assert_eq!(store.store(&verified).await.unwrap().cid, unit);
    let repaired = store.list_servable().unwrap();
    assert!(repaired.contains(&unit));
    assert!(repaired.contains(&a.cid) && repaired.contains(&b.cid));
    for (cid, expected) in [(a.cid, data), (b.cid, other)] {
        assert_eq!(store.get(&cid).await.unwrap().as_ref(), expected);
        assert!(store.list_servable().unwrap().contains(&cid));
    }
}

#[tokio::test]
async fn a_shared_range_reader_withdraws_siblings_and_leaves_repair_to_the_owner() {
    let root = private_root();
    let owner = BlobStore::open_owner(root.path()).await.unwrap();
    let data = bytes(47, 9 * 1024 * 1024);
    let mut other = data.clone();
    other.push(1);
    let a = owner.store(&data).await.unwrap();
    let b = owner.store(&other).await.unwrap();
    let unit = a.chunks[1].cid;
    let reader = BlobStore::open_shared(root.path()).await.unwrap();
    assert_eq!(reader.exists(&a.cid).await, Exists::Verified);
    reader.get(&b.cid).await.unwrap();
    let path = elohim_blob_store::fanout_path(&root.path().join("chunks"), &unit.to_string());
    let mut damaged = std::fs::read(&path).unwrap();
    damaged[0] ^= 1;
    std::fs::write(&path, &damaged).unwrap();

    assert!(reader.get_range(&a.cid, 0, 1).await.is_err());
    let offers = reader.list_servable().unwrap();
    assert!(!offers.contains(&unit));
    assert!(!offers.contains(&a.cid) && !offers.contains(&b.cid));
    assert!(reader.store(&data).await.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), damaged);
    assert_eq!(reader.exists(&a.cid).await, Exists::Corrupt);

    owner.store(&data).await.unwrap();
    assert_eq!(reader.exists(&a.cid).await, Exists::Verified);
    assert!(!reader.list_servable().unwrap().contains(&b.cid));
    assert_eq!(reader.get(&b.cid).await.unwrap().as_ref(), other);
}

#[tokio::test]
async fn missing_tail_withdraws_only_its_payload_after_scrub() {
    let root = private_root();
    let store = BlobStore::open_owner(root.path()).await.unwrap();
    let mut data = bytes(47, 9 * 1024 * 1024);
    let a = store.store(&data).await.unwrap();
    data.push(1);
    let b = store.store(&data).await.unwrap();
    store.scrub().unwrap();
    let tail = a.chunks.last().unwrap().cid;
    assert_ne!(tail, b.chunks.last().unwrap().cid);
    let path = elohim_blob_store::fanout_path(&root.path().join("chunks"), &tail.to_string());
    std::fs::remove_file(path).unwrap();
    assert!(store.get_chunk(&tail).await.is_err());
    let offers = store.list_servable().unwrap();
    assert!(!offers.contains(&tail) && !offers.contains(&a.cid));
    assert!(offers.contains(&b.cid));
    assert_eq!(store.get(&b.cid).await.unwrap().as_ref(), data);
}

/// First parity row from elohim-storage's sharding::tests::parity_vectors_are_pinned
/// (rs-gf8-0x11d-v1, 4+3, 1,000-byte fixture). Check the encoder's pinned CID
/// so this leaf needs neither a runtime dependency nor an erasure implementation.
#[tokio::test]
async fn a_parity_unit_and_a_whole_object_each_need_verified_replacement_bytes() {
    let parity: &[u8] = &[
        89, 216, 165, 127, 92, 142, 166, 109, 24, 251, 90, 255, 78, 209, 211, 70, 81, 97, 123, 135,
        165, 128, 210, 166, 99, 155, 6, 129, 130, 8, 180, 82, 196, 176, 118, 167, 27, 19, 157, 126,
        244, 211, 144, 41, 173, 238, 54, 29, 163, 160, 2, 216, 214, 92, 89, 51, 101, 95, 152, 3,
        150, 174, 159, 41, 7, 158, 134, 172, 161, 21, 227, 125, 55, 84, 6, 85, 20, 49, 66, 67, 33,
        90, 49, 24, 149, 180, 113, 162, 203, 158, 10, 114, 120, 132, 200, 167, 30, 5, 103, 100, 87,
        173, 135, 172, 185, 231, 5, 171, 65, 157, 55, 3, 209, 158, 188, 47, 70, 182, 51, 77, 231,
        222, 63, 167, 82, 38, 254, 150, 0, 219, 138, 95, 17, 28, 232, 18, 242, 4, 109, 64, 40, 96,
        133, 35, 210, 65, 251, 181, 221, 26, 66, 167, 75, 200, 89, 183, 171, 237, 67, 92, 77, 40,
        44, 161, 153, 11, 115, 220, 144, 148, 242, 21, 112, 221, 241, 65, 245, 189, 103, 40, 118,
        168, 137, 207, 116, 99, 56, 42, 147, 89, 107, 152, 50, 94, 16, 234, 207, 163, 0, 231, 167,
        149, 135, 72, 206, 104, 246, 143, 115, 225, 24, 127, 17, 14, 134, 210, 133, 79, 96, 91, 5,
        12, 42, 13, 131, 10, 201, 236, 44, 53, 54, 52, 103, 25, 6, 209, 40, 65, 20, 22, 75, 246,
        108, 143, 157, 31, 9, 105, 51, 82,
    ];
    assert_eq!(
        compute_bytes_cid(parity).to_string(),
        "bafkr4ihx33s2azb2d5cc46nvcj3dbmngtf2c4l2fca54tj63fbjespl33q"
    );
    let local = private_root();
    let remote = private_root();
    let owner = BlobStore::open_owner(local.path()).await.unwrap();
    let peer = BlobStore::open_shared(remote.path()).await.unwrap();
    for original in [b"release manifest".as_slice(), parity] {
        let cid = owner.store(original).await.unwrap().cid;
        assert_eq!(peer.store(original).await.unwrap().cid, cid);
        assert!(owner.list_servable().unwrap().contains(&cid));
        let path = elohim_blob_store::fanout_path(&local.path().join("chunks"), &cid.to_string());
        let mut damaged = original.to_vec();
        damaged[0] ^= 1;
        std::fs::write(path, damaged).unwrap();
        assert!(owner.get(&cid).await.is_err());
        assert!(owner.get_chunk(&cid).await.is_err());
        assert!(!owner.list_servable().unwrap().contains(&cid));

        let verified = peer.get_chunk(&cid).await.unwrap();
        assert_eq!(owner.store(&verified).await.unwrap().cid, cid);
        assert_eq!(owner.get(&cid).await.unwrap().as_ref(), original);
        assert!(owner.list_servable().unwrap().contains(&cid));
    }
}

#[tokio::test]
async fn a_truncated_final_unit_is_withdrawn_and_rechecked_against_the_whole() {
    let root = private_root();
    let backup = private_root();
    let owner = BlobStore::open_owner(root.path()).await.unwrap();
    let peer = BlobStore::open_shared(backup.path()).await.unwrap();
    let data = bytes(47, 9 * 1024 * 1024);
    let stored = owner.store(&data).await.unwrap();
    assert_eq!(peer.store(&data).await.unwrap().cid, stored.cid);
    let tail = stored.chunks.last().unwrap();
    assert!(tail.len < stored.chunks[0].len);
    let path = elohim_blob_store::fanout_path(&root.path().join("chunks"), &tail.cid.to_string());
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(u64::from(tail.len - 1))
        .unwrap();
    assert!(owner.get(&stored.cid).await.is_err());
    let offers = owner.list_servable().unwrap();
    assert!(!offers.contains(&stored.cid) && !offers.contains(&tail.cid));
    assert!(offers.contains(&stored.chunks[0].cid));
    let verified = peer.get(&stored.cid).await.unwrap();
    assert_eq!(owner.store(&verified).await.unwrap().cid, stored.cid);
    assert_eq!(owner.get(&stored.cid).await.unwrap().as_ref(), data);
    assert!(owner.list_servable().unwrap().contains(&tail.cid));
}

/// The legacy /blob root may still have a verified inline copy of a lost
/// chunk. That copy can answer a unit request, but cannot serve the layout.
#[tokio::test]
async fn a_legacy_inline_copy_never_masks_a_missing_layout_unit() {
    let root = private_root();
    let store = BlobStore::new(root.path()).await.unwrap();
    let (data, chunk) = payload_and_chunk();
    let a = store.store(&data).await.unwrap();
    let unit = store.store(&chunk).await.unwrap().cid;
    assert!(store.get_chunk(&a.cid).await.is_err());
    assert!(store.list_servable().unwrap().contains(&a.cid));
    let path = elohim_blob_store::fanout_path(&root.path().join("chunks"), &unit.to_string());
    std::fs::remove_file(path).unwrap();
    assert_eq!(store.get_chunk(&unit).await.unwrap().as_ref(), chunk);
    let offers = store.list_servable().unwrap();
    assert!(offers.contains(&unit));
    assert!(!offers.contains(&a.cid));
}

#[tokio::test]
async fn streamed_repair_excludes_a_deleted_parent_and_a_sibling_with_another_fault() {
    let root = private_root();
    let store = BlobStore::open_owner(root.path()).await.unwrap();
    let mut data = bytes(47, 9 * 1024 * 1024);
    let valid = store.store(&data).await.unwrap();
    data.push(1);
    let damaged = store.store(&data).await.unwrap();
    data.push(2);
    let deleted = store.store(&data).await.unwrap();
    let unit = valid.chunks[1].cid;
    assert_eq!(damaged.chunks[1].cid, unit);
    let tail = damaged.chunks.last().unwrap().cid;
    assert_ne!(valid.chunks.last().unwrap().cid, tail);
    let path = |id: &str| elohim_blob_store::fanout_path(&root.path().join("chunks"), id);
    let repair = std::fs::read(path(&unit.to_string())).unwrap();
    std::fs::remove_file(path(&unit.to_string())).unwrap();
    assert!(store.get_chunk(&unit).await.is_err());
    store.delete(&deleted.cid).await.unwrap();
    let second = std::fs::read(path(&tail.to_string())).unwrap();
    std::fs::remove_file(path(&tail.to_string())).unwrap();
    store
        .store_stream(std::io::Cursor::new(repair))
        .await
        .unwrap();
    let offers = store.list_servable().unwrap();
    assert!(offers.contains(&valid.cid));
    assert!(!offers.contains(&damaged.cid));
    assert!(!offers.contains(&deleted.cid));
    store.store(&second).await.unwrap();
    assert!(store.list_servable().unwrap().contains(&damaged.cid));
}

#[tokio::test]
async fn repairing_one_gap_discovers_a_truncated_sibling_without_a_parent_read() {
    let root = private_root();
    let store = BlobStore::open_owner(root.path()).await.unwrap();
    let data = bytes(47, 9 * 1024 * 1024);
    let parent = store.store(&data).await.unwrap();
    let first = &parent.chunks[0];
    let tail = parent.chunks.last().unwrap();
    let tail_start = data.len() - tail.len as usize;
    let other = store.store(&data[first.len as usize..]).await.unwrap();
    assert!(other.chunks.iter().any(|c| c.cid == tail.cid));
    let path = |cid: ByteCid| {
        elohim_blob_store::fanout_path(&root.path().join("chunks"), &cid.to_string())
    };
    std::fs::remove_file(path(first.cid)).unwrap();
    assert!(store.get_chunk(&first.cid).await.is_err());
    assert!(store.list_servable().unwrap().contains(&other.cid));
    std::fs::write(path(tail.cid), &data[tail_start..data.len() - 1]).unwrap();
    store.store(&data[..first.len as usize]).await.unwrap();
    let offers = store.list_servable().unwrap();
    assert!(offers.contains(&first.cid));
    for cid in [parent.cid, other.cid, tail.cid] {
        assert!(!offers.contains(&cid));
    }
}
