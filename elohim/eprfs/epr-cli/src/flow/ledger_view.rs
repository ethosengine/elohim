//! The one read boundary between this CLI and the flow store (design
//! `genesis/docs/superpowers/specs/2026-12-13-station-records-cross-design.md` §3).
//!
//! The flow log holds two kinds of line. Local records are this device's own ledger. Crossing
//! envelopes (`station-record@1`, folded from a sibling or written here for one) and the store's
//! incarnation marker are transport: they say what another device holds, and they are never local
//! evidence. Every CLI reader opens or decodes the store through this module, so the default is
//! the local view: [`LocalFlowStore`] (and its [`LocalFlowTransaction`]) and [`decode`] leave every
//! envelope out, and [`local_text`] gives the local bytes for size budgets and input digests.
//!
//! Crossing and transport are the only readers that need the envelopes. They ask by name:
//! [`open_raw_for_crossing`] and [`decode_raw_for_crossing`]. A structural test below refuses a
//! direct `SidecarFlowStore::open` or `decode_flow_records` anywhere else in this crate's
//! non-test code.

use std::path::Path;

use cid::Cid;
use elohim_epr_rea::store::{FlowRecordPrefix, SidecarFlowTransaction};
use elohim_epr_rea::{FlowRecord, FlowStore, Result, SidecarFlowStore};

use super::station_crossing::{is_envelope_record, local_records};

/// The flow store at a root, read as this device's ledger: envelopes are left out of every read.
/// Appends pass through unchanged.
#[derive(Debug)]
pub struct LocalFlowStore {
    raw: SidecarFlowStore,
}

impl LocalFlowStore {
    /// Open the store under `root` exactly as [`SidecarFlowStore::open`] does (creating the log
    /// when it is absent and no feedback state exists).
    ///
    /// # Errors
    ///
    /// When the store cannot be opened.
    pub fn open(root: &Path) -> Result<Self> {
        Ok(Self {
            raw: SidecarFlowStore::open(root)?,
        })
    }

    /// Whether a log exists under `root`, without creating one (see [`SidecarFlowStore::probe`]).
    ///
    /// # Errors
    ///
    /// When an existing log cannot be read.
    pub fn probe(root: &Path) -> Result<bool> {
        SidecarFlowStore::probe(root)
    }

    /// The log's path.
    pub fn log_path(&self) -> &Path {
        self.raw.log_path()
    }

    /// The store's process-exclusive transaction, read through the same local view.
    ///
    /// # Errors
    ///
    /// When the coordination lock cannot be taken.
    pub fn transaction(&self) -> Result<LocalFlowTransaction> {
        Ok(LocalFlowTransaction {
            raw: self.raw.transaction()?,
        })
    }

    /// One captured prefix's local records, each with the byte offset of its own line, and the
    /// prefix's end. Offsets are physical; envelope lines are skipped, not renumbered.
    ///
    /// # Errors
    ///
    /// When the log cannot be read or decoded.
    pub fn records_with_offsets(&self) -> Result<FlowRecordPrefix> {
        let mut prefix = self.raw.records_with_offsets()?;
        prefix
            .records
            .retain(|(_, _, record)| !is_envelope_record(record));
        Ok(prefix)
    }
}

impl FlowStore for LocalFlowStore {
    fn append(&mut self, record: FlowRecord) -> Result<Cid> {
        self.raw.append(record)
    }

    fn append_batch(&mut self, records: Vec<FlowRecord>) -> Result<Vec<Cid>> {
        self.raw.append_batch(records)
    }

    fn records(&self) -> Result<Vec<(Cid, FlowRecord)>> {
        Ok(local_records(self.raw.records()?))
    }
}

/// A [`SidecarFlowTransaction`] read through the local view.
pub struct LocalFlowTransaction {
    raw: SidecarFlowTransaction,
}

impl LocalFlowTransaction {
    /// Feedback evidence read under this transaction's lock (see
    /// [`SidecarFlowTransaction::feedback_records`]).
    ///
    /// # Errors
    ///
    /// As the sidecar transaction's own read.
    pub fn feedback_records(
        &mut self,
        policy: elohim_epr_rea::feedback::Policy,
    ) -> Result<Vec<elohim_epr_rea::feedback::Entry>> {
        self.raw.feedback_records(policy)
    }
}

impl FlowStore for LocalFlowTransaction {
    fn append(&mut self, record: FlowRecord) -> Result<Cid> {
        self.raw.append(record)
    }

    fn append_batch(&mut self, records: Vec<FlowRecord>) -> Result<Vec<Cid>> {
        self.raw.append_batch(records)
    }

    fn records(&self) -> Result<Vec<(Cid, FlowRecord)>> {
        Ok(local_records(self.raw.records()?))
    }
}

/// Decode a captured log (a snapshot, an archive, another store's bytes) as local records.
///
/// # Errors
///
/// When the bytes do not decode as a flow log.
pub fn decode(contents: &str) -> Result<Vec<(Cid, FlowRecord)>> {
    Ok(local_records(elohim_epr_rea::decode_flow_records(
        contents,
    )?))
}

/// The local ledger's own lines, and how many bytes of transport sit beside them.
#[derive(Debug)]
pub struct LocalText {
    /// Every local record's line, in append order, newline-terminated.
    pub text: String,
    /// The bytes of the transport lines left out of `text`.
    pub transport_bytes: u64,
}

impl LocalText {
    /// The local lines' size in bytes.
    pub fn local_bytes(&self) -> u64 {
        self.text.len() as u64
    }
}

/// The local lines of the store under `root`, read from one captured prefix; `None` when the log
/// is absent. Never creates a log.
///
/// # Errors
///
/// When the log cannot be read or decoded.
pub fn local_text(root: &Path) -> Result<Option<LocalText>> {
    if !SidecarFlowStore::probe(root)? {
        return Ok(None);
    }
    let store = SidecarFlowStore::open(root)?;
    let prefix = store.records_with_offsets()?;
    let bytes = std::fs::read(store.log_path())?;
    let end = usize::try_from(prefix.end_offset)
        .unwrap_or(usize::MAX)
        .min(bytes.len());
    let bytes = &bytes[..end];
    let mut text = Vec::with_capacity(bytes.len());
    let mut transport_bytes = 0u64;
    let starts: Vec<usize> = prefix
        .records
        .iter()
        .map(|(offset, _, _)| usize::try_from(*offset).unwrap_or(end).min(end))
        .collect();
    for (index, (_, _, record)) in prefix.records.iter().enumerate() {
        let start = starts[index];
        let stop = starts.get(index + 1).copied().unwrap_or(end);
        let line = &bytes[start..stop];
        if is_envelope_record(record) {
            transport_bytes += line.len() as u64;
        } else {
            text.extend_from_slice(line);
        }
    }
    let text = String::from_utf8(text)
        .map_err(|error| elohim_epr_rea::FabricError::Decode(error.to_string()))?;
    Ok(Some(LocalText {
        text,
        transport_bytes,
    }))
}

/// The raw store, envelopes included. Only crossing (emission, repair, readings of what folded)
/// and peer transport (what the channel serves, folds and counts) read through this.
///
/// # Errors
///
/// When the store cannot be opened.
pub fn open_raw_for_crossing(root: &Path) -> Result<SidecarFlowStore> {
    SidecarFlowStore::open(root)
}

/// Decode a captured log with its envelopes. Crossing and transport only.
///
/// # Errors
///
/// When the bytes do not decode as a flow log.
pub fn decode_raw_for_crossing(contents: &str) -> Result<Vec<(Cid, FlowRecord)>> {
    elohim_epr_rea::decode_flow_records(contents)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// The forms that read the flow store around this boundary.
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

    /// Every CLI reader goes through this module: no other non-test source opens or decodes the
    /// flow store directly (review of 592cddbc25, findings 1, 2 and 11).
    #[test]
    fn no_reader_opens_or_decodes_the_flow_store_around_the_boundary() {
        // gate-reads: elohim/eprfs/epr-cli/src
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
            if rel == "flow/ledger_view.rs" || rel.ends_with("/tests.rs") {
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
            "read the flow store through flow::ledger_view (or its named raw read):\n{}",
            found.join("\n")
        );
    }
}
