use super::*;
use crate::{load_verified_tree, test_support::CountingStorage, FetchPolicy, TreeEntry};

fn identity() -> SourceIdentity {
    // The adapter chooses this encoding. Core only stores the resulting bytes.
    let git_ref = (
        "repo:fixture",
        serde_bytes::Bytes::new(&[7; 20]),
        serde_bytes::Bytes::new(&[4; 20]),
    );
    SourceIdentity {
        kind: "git".into(),
        reference: serde_ipld_dagcbor::to_vec(&git_ref).unwrap(),
    }
}

fn path(raw: &[u8]) -> TreePath {
    TreePath::from_slash_bytes(raw).unwrap()
}

fn file(name: &[u8], cid: &BlobCid) -> TreeEntry {
    TreeEntry {
        name: name.to_vec(),
        kind: TreeEntryKind::File {
            blob: cid.clone().into(),
            executable: false,
        },
    }
}

async fn seal(store: &CountingStorage, root: &BlobCid) -> BlobCid {
    let limits = TreeLimits::default();
    let tree = load_verified_tree(store, root, FetchPolicy::LocalOnly, &limits)
        .await
        .unwrap();
    seal_source(store, &tree, identity(), &limits)
        .await
        .unwrap()
}

#[tokio::test]
async fn metadata_only_until_the_consumer_opens_the_three_leaves() {
    let mut store = CountingStorage::new();
    let mut files = Vec::new();
    for n in 0..2500 {
        let name = format!("other-{n}");
        let cid = store.put_leaf(name.as_bytes());
        files.push(file(name.as_bytes(), &cid));
    }
    let unrelated = store.put_tree(files);
    let code = store.put_leaf(b"#include \"include\"");
    let symlink = store.put_leaf(b"real.h");
    let header = store.put_leaf(b"#define N 12");
    let root = store.put_tree(vec![
        file(b"main.c", &code),
        file(b"real.h", &header),
        TreeEntry {
            name: b"include".to_vec(),
            kind: TreeEntryKind::Symlink {
                target: symlink.clone().into(),
            },
        },
        TreeEntry {
            name: vec![0xff],
            kind: TreeEntryKind::Directory {
                tree: unrelated.clone().into(),
            },
        },
    ]);
    let original = store.blobs[&root].clone();
    let descriptor = seal(&store, &root).await;
    assert_eq!(descriptor, seal(&store, &root).await);
    assert_eq!(store.blobs[&root], original);
    assert_eq!(BlobCid::compute(&original), root);
    assert!(!store.written().contains(&root));

    store.reset();
    let limits = TreeLimits::default();
    let mut view = Hydrator::open(&store, &descriptor, &limits).await.unwrap();
    assert_eq!(view.descriptor().identity, identity());
    let listed = view.list(&path(&[0xff])).await.unwrap();
    assert_eq!(listed.len(), 2500);
    let mut total = 0;
    for (name, info) in &listed {
        let stat = view.lstat(&path(&[0xff]).join(name)).await.unwrap();
        assert_eq!(stat, *info);
        let TreeEntryKind::File { blob, .. } = &stat.kind else {
            panic!("expected file")
        };
        assert_eq!(
            stat.logical_bytes,
            store.blobs[blob.as_blob_cid()].len() as u64
        );
        total += stat.logical_bytes;
    }
    assert_eq!(
        view.lookup(&path(&[0xff])).await.unwrap().logical_bytes,
        total
    );
    assert_eq!(
        view.lstat(&path(b"include")).await.unwrap().logical_bytes,
        6
    );
    let mut records = store.written();
    records.extend([root, unrelated]);
    let fetched = store.fetched();
    assert_eq!(fetched.len(), 5);
    assert!(fetched.iter().all(|cid| records.contains(cid)));
    assert_eq!(view.stats().metadata_nodes, 5);
    assert_eq!(view.stats().leaves, 0);

    store.reset();
    assert_eq!(
        view.read(&path(b"main.c")).await.unwrap(),
        store.blobs[&code]
    );
    let target = view.read(&path(b"include")).await.unwrap();
    assert_eq!(
        view.read(&path(&target)).await.unwrap(),
        store.blobs[&header]
    );
    assert_eq!(
        view.read(&path(&target)).await.unwrap(),
        store.blobs[&header]
    );
    assert_eq!(store.fetched(), vec![code, symlink, header]);
    assert_eq!(view.stats().leaves, 3);
    assert!(view.stats().local_hits > 0);
}

#[tokio::test]
async fn corrupt_metadata_wrong_leaf_length_and_missing_body_are_distinct() {
    let limits = TreeLimits::default();
    let mut store = CountingStorage::new();
    let leaf = store.put_leaf(b"1234");
    let root = store.put_tree(vec![file(b"file", &leaf)]);
    let cid = seal(&store, &root).await;
    let mut view = Hydrator::open(&store, &cid, &limits).await.unwrap();
    let desc = view.descriptor().clone();
    let meta_cid = desc.metadata.as_blob_cid();
    let mut meta: MountMetadata = decode(
        &store
            .fetch_blob(meta_cid, FetchPolicy::LocalOnly)
            .await
            .unwrap()
            .bytes,
        &limits,
    )
    .unwrap();
    meta.entries[0] = MountEntry::Leaf { bytes: 3 };
    meta.logical_bytes = 3;
    let wrong = persist(&store, &meta, &limits).await.unwrap();
    let wrong_desc = persist(
        &store,
        &SourceDescriptor {
            metadata: wrong.into(),
            ..desc.clone()
        },
        &limits,
    )
    .await
    .unwrap();
    let mut wrong_view = Hydrator::open(&store, &wrong_desc, &limits).await.unwrap();
    assert!(
        matches!(wrong_view.read(&path(b"file")).await, Err(TreeError::Invalid(reason)) if reason == "source leaf length mismatch")
    );

    assert_eq!(view.list(&TreePath::root()).await.unwrap().len(), 1);
    drop(view);
    store.remove(&leaf);
    let mut missing = Hydrator::open(&store, &cid, &limits).await.unwrap();
    assert!(
        matches!(missing.read(&path(b"file")).await, Err(TreeError::Incomplete {cid, ..}) if cid == leaf)
    );
    store.tamper(meta_cid, Bytes::from_static(b"corrupt directory metadata"));
    let mut corrupt = Hydrator::open(&store, &cid, &limits).await.unwrap();
    assert!(
        matches!(corrupt.lstat(&path(b"file")).await, Err(TreeError::Integrity(cid)) if &cid == meta_cid)
    );
}

#[tokio::test]
async fn zero_directory_depth_allows_root_files_without_opening_child_directories() {
    let mut store = CountingStorage::new();
    let leaf = store.put_leaf(b"flat");
    let child = store.put_tree(vec![]);
    let root = store.put_tree(vec![
        file(b"file", &leaf),
        TreeEntry {
            name: b"child".to_vec(),
            kind: TreeEntryKind::Directory {
                tree: child.clone().into(),
            },
        },
    ]);
    let descriptor = seal(&store, &root).await;
    store.reset();
    let limits = TreeLimits {
        max_depth: 0,
        ..TreeLimits::default()
    };
    let mut view = Hydrator::open(&store, &descriptor, &limits).await.unwrap();
    assert_eq!(view.list(&TreePath::root()).await.unwrap().len(), 2);
    assert_eq!(view.lstat(&path(b"file")).await.unwrap().logical_bytes, 4);
    assert_eq!(view.read(&path(b"file")).await.unwrap().as_ref(), b"flat");
    assert!(matches!(
        view.list(&path(b"child")).await,
        Err(TreeError::Budget("tree depth"))
    ));
    assert!(!store.fetched().contains(&child));
}

#[tokio::test]
async fn producer_depth_frames_do_not_consume_pending_directory_capacity() {
    let mut store = CountingStorage::new();
    let leaf = store.put_leaf(b"deep");
    let mut root = store.put_tree(vec![file(b"file", &leaf)]);
    for _ in 0..8 {
        root = store.put_tree(vec![TreeEntry {
            name: b"child".to_vec(),
            kind: TreeEntryKind::Directory { tree: root.into() },
        }]);
    }
    let limits = TreeLimits {
        max_pending_entries: 1,
        ..TreeLimits::default()
    };
    let verified = load_verified_tree(&store, &root, FetchPolicy::LocalOnly, &limits)
        .await
        .unwrap();
    seal_source(&store, &verified, identity(), &limits)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_raw_child_metadata_link_is_refused_before_reading_the_body() {
    let mut store = CountingStorage::new();
    let body = store.put_leaf(b"unrelated body");
    let child = store.put_tree(vec![]);
    let root = store.put_tree(vec![TreeEntry {
        name: b"child".to_vec(),
        kind: TreeEntryKind::Directory { tree: child.into() },
    }]);
    let limits = TreeLimits::default();
    let mount = MountMetadata {
        version: VERSION,
        directory: root.clone().into(),
        logical_bytes: 0,
        entries: vec![MountEntry::Directory {
            bytes: 0,
            metadata: body.clone().into(),
        }],
    };
    let metadata = persist(&store, &mount, &limits).await.unwrap();
    let descriptor = SourceDescriptor {
        version: VERSION,
        identity: identity(),
        root: root.into(),
        metadata: metadata.into(),
    };
    let cid = persist(&store, &descriptor, &limits).await.unwrap();
    store.reset();
    let mut view = Hydrator::open(&store, &cid, &limits).await.unwrap();
    assert!(matches!(
        view.list(&path(b"child")).await,
        Err(TreeError::Invalid(_))
    ));
    assert!(!store.fetched().contains(&body));
}
