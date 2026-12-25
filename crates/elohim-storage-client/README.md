# elohim-storage-client

Rust client SDK for elohim-storage sync API.

## Usage

Add to your `Cargo.toml`:

```toml
[dependencies]
elohim-storage-client = { path = "../elohim-storage-client" }
```

### Basic HTTP Client

This example assumes a Tokio runtime and an existing document named `graph:my-doc`.
For a read-only check, omit the call under `// Apply changes`. To write,
supply `changes_bytes` from your local Automerge document. Capture
`let before = doc.get_heads();` before editing the document, commit the edit,
then use `let changes_bytes = doc.save_after(&before);`. The preceding
`get_changes_since` call downloads server changes. It does not produce your local edit.

```rust
use elohim_storage_client::{StorageClient, StorageConfig, ListOptions};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = StorageClient::new(StorageConfig {
        base_url: "http://localhost:8080".into(),
        app_id: "lamad".into(),
        api_key: std::env::var("STORAGE_API_KEY").ok(),
        timeout_secs: 30,
    });

    // List documents
    let response = client.list_documents(ListOptions {
        prefix: Some("graph".into()),
        limit: Some(100),
        ..Default::default()
    }).await?;

    // Get document heads
    let heads = client.get_heads("graph:my-doc").await?;

    // Get changes since known heads
    let changes = client.get_changes_since("graph:my-doc", &heads.heads).await?;

    // Apply changes
    let result = client.apply_changes("graph:my-doc", &[changes_bytes]).await?;

    Ok(())
}
```

### Automerge Sync Helper

For higher-level Automerge document operations:

```rust
use elohim_storage_client::{StorageClient, StorageConfig, AutomergeSync};
use automerge::transaction::Transactable;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = StorageClient::new(StorageConfig {
        base_url: "http://localhost:8080".into(),
        app_id: "lamad".into(),
        ..Default::default()
    });
    let mut sync = AutomergeSync::new(client);

    // Load document (creates empty if doesn't exist)
    let mut doc = sync.load("graph:my-doc").await?;

    // Make local changes
    doc.transact::<_, _, automerge::AutomergeError>(|tx| {
        tx.put(automerge::ROOT, "title", "Updated Title")?;
        Ok(())
    })?;

    // Save to server
    sync.save("graph:my-doc", &doc).await?;

    // Bidirectional sync (get server changes + send local changes)
    let result = sync.sync("graph:my-doc", doc).await?;
    println!("Changed: {}, Heads: {:?}", result.changed, result.heads);

    Ok(())
}
```

### Blob Storage

```rust
// Store a blob
// (the byte CID is computed client-side and sent as PUT /blob/{cid})
let receipt = client.put_blob(&image_data, "image/png").await?;
println!("Stored as: {}", receipt.blob_cid);

// Get a blob
let data = client.get_blob(&receipt.blob_cid).await?;

// Check if blob exists
let exists = client.blob_exists(&receipt.blob_cid).await?;
```

## API Reference

### StorageClient

| Method | Description |
|--------|-------------|
| `list_documents(options)` | List documents with pagination |
| `get_document(doc_id)` | Get document info |
| `get_heads(doc_id)` | Get current document heads |
| `get_changes_since(doc_id, heads)` | Get changes since given heads |
| `apply_changes(doc_id, changes)` | Apply changes to document |
| `count_documents()` | Get document count |
| `put_blob(data, mime_type)` | Store a blob (`PUT /blob/{cid}`), returns `PutBlobReceipt` |
| `get_blob(&ByteCid)` | Get blob data |
| `blob_exists(&ByteCid)` | Check if blob exists |

### AutomergeSync

| Method | Description |
|--------|-------------|
| `load(doc_id)` | Load document from server |
| `save(doc_id, doc)` | Save local changes to server |
| `sync(doc_id, doc)` | Bidirectional sync |
| `exists(doc_id)` | Check if document exists |
| `forget(doc_id)` | Clear local head tracking |

## License

AGPL-3.0

