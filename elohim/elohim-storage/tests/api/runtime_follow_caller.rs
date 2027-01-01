//! Who may change, over HTTP, the release channels this node follows.
//!
//! `POST /admin/runtime-config/follow` records a follow act and rewrites the
//! node's watched runtime-config file. The handler reads that file's path from
//! the process environment, so the test runs itself again as a child process
//! with the variable set: no other test in this binary sees it.

use std::sync::Arc;
use std::time::Duration;

use elohim_storage::blob_store::BlobStore;
use elohim_storage::http::HttpServer;
use serde_json::{json, Value};

const CHILD: &str = "RUNTIME_FOLLOW_CALLER_CHILD";
const TEST: &str =
    "runtime_follow_caller::only_a_json_request_from_this_machine_changes_the_follow_set";
const CHANNEL: &str = "runtime:config:test:follow-caller";

#[tokio::test]
async fn only_a_json_request_from_this_machine_changes_the_follow_set() {
    if std::env::var_os(CHILD).is_none() {
        let dir = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .env(
                "ELOHIM_RUNTIME_CONFIG_PATH",
                dir.path().join("node/runtime.toml"),
            )
            .env_remove("ELOHIM_RUNTIME_MANIFEST_PATH")
            .env_remove("ELOHIM_TRUSTED_PROXIES")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains("1 passed"), "{stdout}");
        return;
    }

    let config = std::path::PathBuf::from(std::env::var_os("ELOHIM_RUNTIME_CONFIG_PATH").unwrap());
    let node_dir = config.parent().unwrap().to_owned();
    std::fs::create_dir_all(&node_dir).unwrap();
    let untouched = || std::fs::read_dir(&node_dir).unwrap().next().is_none();

    let blob_dir = tempfile::tempdir().unwrap();
    let blobs = Arc::new(BlobStore::new(blob_dir.path().join("blobs")).await.unwrap());
    let server = HttpServer::new(blobs, "127.0.0.1:0".parse().unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/admin/runtime-config/follow",
        listener.local_addr().unwrap()
    );
    let serving = tokio::spawn(Arc::new(server).serve(listener));
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap();
    let follow = json!({ "channel": CHANNEL, "mode": "observe" });

    // From elsewhere, through a proxy on this machine (the doorway forwards).
    let response = client
        .post(&url)
        .header("x-forwarded-for", "198.51.100.7")
        .json(&follow)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "device_caller_not_local", "{body}");
    assert!(untouched(), "a forwarded request changed the follow set");

    // From a page on another site, open in a browser on this machine.
    let response = client
        .post(&url)
        .header("origin", "https://elsewhere.example")
        .json(&follow)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "consent_origin_refused", "{body}");
    assert!(untouched(), "a cross-site request changed the follow set");

    // From this machine, as JSON with no Origin: how the household steps ask.
    let response = client.post(&url).json(&follow).send().await.unwrap();
    let status = response.status();
    let text = response.text().await.unwrap();
    assert!(status.is_success(), "{status}: {text}");
    let written = std::fs::read_to_string(&config).unwrap();
    assert!(written.contains(CHANNEL), "{written}");

    serving.abort();
}
