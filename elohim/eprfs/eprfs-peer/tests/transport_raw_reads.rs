//! Every open of the flow store in eprfs-peer is the transport's named raw read
//! (`open_transport_store`): no other non-test source opens or decodes the store directly
//! (confirm review of the Phase B fixes; the local-ledger view lives in epr-cli).

use std::path::{Path, PathBuf};

const RAW_FORMS: [&str; 4] = [
    "SidecarFlowStore::open(",
    "decode_flow_records(",
    "SidecarFlowTransaction",
    "flow_contents(",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_store_open_is_the_transports_named_raw_read() {
    // gate-reads: elohim/eprfs/eprfs-peer/src
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut found = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .to_string();
        if rel == "transport_store.rs" || rel.ends_with("/tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        // A `#[cfg(test)]` module is fixture code: it is skipped to its closing brace.
        let mut skip_depth: Option<i64> = None;
        for (number, line) in lines.iter().enumerate() {
            let code = line.trim_start();
            if let Some(depth) = skip_depth.as_mut() {
                *depth += code.matches('{').count() as i64;
                *depth -= code.matches('}').count() as i64;
                if *depth <= 0 {
                    skip_depth = None;
                }
                continue;
            }
            if code == "#[cfg(test)]"
                && lines
                    .get(number + 1)
                    .is_some_and(|next| next.trim_start().starts_with("mod "))
            {
                skip_depth = Some(0);
                continue;
            }
            if code.starts_with("//") {
                continue;
            }
            if RAW_FORMS.iter().any(|form| code.contains(form)) {
                found.push(format!("{rel}:{}: {}", number + 1, code));
            }
        }
    }
    assert!(
        found.is_empty(),
        "open the flow store through crate::open_transport_store:\n{}",
        found.join("\n")
    );
}

/// Final review of 92d865561d: the transport's raw read is crate-private, so the CLI (or any other
/// crate) cannot open the store around its own local-ledger view through this crate.
#[test]
fn the_transport_read_is_never_exported() {
    // gate-reads: elohim/eprfs/eprfs-peer/src
    let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let lib = std::fs::read_to_string(src.join("lib.rs")).unwrap();
    let module = std::fs::read_to_string(src.join("transport_store.rs")).unwrap();
    assert!(
        lib.contains("pub(crate) use transport_store::open_transport_store;")
            && !lib.contains("pub use transport_store")
            && !lib.contains("pub mod transport_store"),
        "lib.rs must keep open_transport_store crate-private"
    );
    assert!(module.contains("pub(crate) fn open_transport_store("));
}
