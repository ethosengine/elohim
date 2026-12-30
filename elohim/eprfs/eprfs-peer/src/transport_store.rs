//! The transport's one raw read of the flow store.
//!
//! What the channel serves, fetches into and folds into is the whole flow log, crossing envelopes
//! included: transport carries them, and only epr-cli's local-ledger view reads them away. Every
//! open of the store in this crate goes through [`open_transport_store`], so a reader of local
//! records never opens it here by accident (confirm review of the Phase B fixes;
//! `tests/transport_raw_reads.rs` holds the rule). It is crate-private, so no other crate can open
//! the store around its own reading of it (final review of 92d865561d).
//!
//! The lease view reads crossing envelopes too, from a store its caller opened raw by name. It keeps
//! what it built from the first part of the log, so it decodes only the rest, through
//! [`decode_transport_records`].

use std::path::Path;

use cid::Cid;
use elohim_epr_rea::{decode_flow_records, FabricError, FlowRecord, SidecarFlowStore};

/// Open the flow store at `root` for transport: serving, fetching and folding.
///
/// # Errors
///
/// When the store cannot be opened.
pub(crate) fn open_transport_store(root: &Path) -> Result<SidecarFlowStore, FabricError> {
    SidecarFlowStore::open(root)
}

/// Decode whole lines of the raw log, recomputing each CID. Crossing envelopes are included, so
/// only a reader that means to read them may call it.
///
/// # Errors
///
/// When a line is no record, or its CID does not match its bytes.
pub(crate) fn decode_transport_records(text: &str) -> Result<Vec<(Cid, FlowRecord)>, FabricError> {
    decode_flow_records(text)
}
