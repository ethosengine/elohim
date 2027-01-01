//! URL encoding must preserve the identity already written by the sync producer.
//! Seed DocStore directly: writing and reading the same wrong HTTP key is no oracle.

use std::sync::Arc;
use std::time::Duration;

use automerge::{transaction::Transactable, Automerge, ReadDoc};
use base64::{engine::general_purpose::STANDARD, Engine};
use elohim_storage::blob_store::BlobStore;
use elohim_storage::http::HttpServer;
use elohim_storage::sync::{DocStore, StreamTracker, SyncManager};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::task::AbortHandle;

const APP: &str = "elohim";
/// A namespace whose documents are not projections of content rows.
const OTHER_APP: &str = "document-ids";
const IDS: &[&str] = &[
    "node:household mental load",
    "node:colon:care",
    "node:progress 100%",
    "node:room/care",
    "node:room%2Fcare",
    "node:care/heads",
];

struct Fixture {
    base: String,
    store: Arc<DocStore>,
    client: reqwest::Client,
    server: AbortHandle,
    _dir: TempDir,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn fixture(app: &str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(
        DocStore::at_path(dir.path().join("sync.sled"))
            .await
            .unwrap(),
    );
    for id in IDS {
        let mut doc = Automerge::new();
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            tx.put(automerge::ROOT, "logicalId", *id)?;
            Ok(())
        })
        .unwrap();
        store.save(app, id, &doc).await.unwrap();
    }
    let blobs = Arc::new(BlobStore::new(dir.path().join("blobs")).await.unwrap());
    let sync = Arc::new(SyncManager::new(
        store.clone(),
        Arc::new(StreamTracker::new()),
    ));
    let server = HttpServer::new(blobs, "127.0.0.1:0".parse().unwrap()).with_sync_manager(sync);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!(
        "http://{}/sync/v1/{app}/docs",
        listener.local_addr().unwrap()
    );
    let server = tokio::spawn(Arc::new(server).serve(listener)).abort_handle();
    Fixture {
        base,
        store,
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap(),
        server,
        _dir: dir,
    }
}

/// The stored document with one edit, and that edit as the wire carries it.
fn edited(stored: &[u8], value: &str) -> (Automerge, Vec<String>) {
    let mut doc = Automerge::load(stored).unwrap();
    let old_heads = doc.get_heads();
    doc.transact::<_, _, automerge::AutomergeError>(|tx| {
        tx.put(automerge::ROOT, "httpEdit", value)?;
        Ok(())
    })
    .unwrap();
    let changes = doc
        .get_changes(&old_heads)
        .iter()
        .map(|change| STANDARD.encode(change.raw_bytes()))
        .collect();
    (doc, changes)
}

async fn response_json(response: reqwest::Response, context: &str) -> Value {
    let status = response.status();
    let body = response.text().await.unwrap();
    assert_eq!(status, reqwest::StatusCode::OK, "{context}: {body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn encoded_document_ids_resolve_the_directly_saved_document() {
    let fixture = fixture(APP).await;
    // The first assertion fails on the original dispatcher: a real HTTP GET of
    // node:household mental load returns 404 although its logical key exists.
    for id in IDS {
        let encoded = utf8_percent_encode(id, NON_ALPHANUMERIC).to_string();
        let url = format!("{}/{encoded}", fixture.base);
        let body = response_json(fixture.client.get(&url).send().await.unwrap(), id).await;
        let stored = fixture.store.get(APP, id).await.unwrap().unwrap();
        assert_eq!(body["docId"], *id);
        assert_eq!(body["heads"], json!(stored.heads));
        assert!(!stored.heads.is_empty());

        let body = response_json(
            fixture
                .client
                .get(format!("{url}/heads"))
                .send()
                .await
                .unwrap(),
            id,
        )
        .await;
        assert_eq!(body["docId"], *id);
        assert_eq!(body["heads"], json!(stored.heads));

        let body = response_json(
            fixture
                .client
                .get(format!("{url}/changes"))
                .send()
                .await
                .unwrap(),
            id,
        )
        .await;
        assert_eq!(body["docId"], *id);
        assert_eq!(body["newHeads"], json!(stored.heads));
        let mut downloaded = Automerge::new();
        for change in body["changes"].as_array().unwrap() {
            downloaded
                .load_incremental(&STANDARD.decode(change.as_str().unwrap()).unwrap())
                .unwrap();
        }
        assert_eq!(
            downloaded
                .get(automerge::ROOT, "logicalId")
                .unwrap()
                .unwrap()
                .0
                .to_str(),
            Some(*id),
        );
        assert!(fixture.store.get(APP, &encoded).await.unwrap().is_none());
    }
}

#[tokio::test]
async fn encoded_changes_update_only_the_directly_saved_logical_key() {
    let fixture = fixture(OTHER_APP).await;
    for id in IDS {
        let encoded = utf8_percent_encode(id, NON_ALPHANUMERIC).to_string();
        let original = fixture.store.get(OTHER_APP, id).await.unwrap().unwrap();
        let (doc, changes) = edited(&original.data, id);
        let body = response_json(
            fixture
                .client
                .post(format!("{}/{encoded}/changes", fixture.base))
                .json(&json!({ "changes": changes }))
                .send()
                .await
                .unwrap(),
            id,
        )
        .await;
        assert_eq!(body["docId"], *id);
        let stored = fixture.store.get(OTHER_APP, id).await.unwrap().unwrap();
        let expected_heads: Vec<_> = doc
            .get_heads()
            .iter()
            .map(|head| hex::encode(head.0))
            .collect();
        assert_eq!(stored.heads, expected_heads);
        assert_eq!(body["newHeads"], json!(expected_heads));
        let saved = Automerge::load(&stored.data).unwrap();
        assert_eq!(
            saved
                .get(automerge::ROOT, "httpEdit")
                .unwrap()
                .unwrap()
                .0
                .to_str(),
            Some(*id)
        );
        assert!(fixture
            .store
            .get(OTHER_APP, &encoded)
            .await
            .unwrap()
            .is_none());
    }
}

#[tokio::test]
async fn a_content_document_is_read_over_http_and_not_written() {
    let fixture = fixture(APP).await;
    let id = "node:colon:care";
    let original = fixture.store.get(APP, id).await.unwrap().unwrap();
    let (_, changes) = edited(&original.data, id);
    let origin = fixture.base.strip_suffix("/elohim/docs").unwrap();

    for (app, doc) in [
        ("elohim", "node:colon:care"),
        ("elohim", "node%3Acolon%3Acare"),
        ("elohim", "%6eode:colon:care"),
        ("elohim", "%6Eode%3acolon:care"),
        ("%65lohim", "node:colon:care"),
        ("%65%6C%6fhim", "%6eode%3Acolon%3Acare"),
    ] {
        let url = format!("{origin}/{app}/docs/{doc}/changes");
        let response = fixture
            .client
            .post(&url)
            .json(&json!({ "changes": changes }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN, "{url}");
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["code"], "content_document_read_only", "{url}");
    }

    let stored = fixture.store.get(APP, id).await.unwrap().unwrap();
    assert_eq!(stored.heads, original.heads);
    // The namespace is the store key as sent, so an encoded one must not have
    // started a document of its own either.
    for app in ["%65lohim", "%65%6C%6fhim"] {
        assert!(fixture.store.get(app, id).await.unwrap().is_none(), "{app}");
    }

    let url = format!("{}/node%3Acolon%3Acare/changes", fixture.base);
    let body = response_json(fixture.client.get(&url).send().await.unwrap(), id).await;
    assert_eq!(body["newHeads"], json!(original.heads));
}

#[tokio::test]
async fn a_document_that_is_not_a_content_row_is_still_written_over_http() {
    let fixture = fixture(APP).await;
    let id = "graph:shared-list";
    let (doc, changes) = edited(&Automerge::new().save(), id);
    let body = response_json(
        fixture
            .client
            .post(format!("{}/graph%3Ashared-list/changes", fixture.base))
            .json(&json!({ "changes": changes }))
            .send()
            .await
            .unwrap(),
        id,
    )
    .await;
    let heads: Vec<_> = doc.get_heads().iter().map(|h| hex::encode(h.0)).collect();
    assert_eq!(body["newHeads"], json!(heads));
}
