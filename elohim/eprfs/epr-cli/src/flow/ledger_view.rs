//! The one read boundary between this CLI and the flow store (design
//! `genesis/docs/superpowers/specs/2026-12-13-station-records-cross-design.md` §3).
//!
//! The flow log holds two kinds of line. Local records are this device's own ledger. Crossing
//! envelopes (`station-record@1`, folded from a sibling or written here for one) and the store's
//! incarnation marker are transport: they say what another device holds, and they are never local
//! evidence. Every CLI reader opens or decodes the store through this module, so the default is
//! the local view: [`LocalFlowStore`] (and its [`LocalFlowTransaction`]) and [`decode`] leave every
//! envelope out, and [`local_text_within`] gives the local bytes for size budgets and input digests.
//!
//! Crossing and transport are the only readers that need the envelopes. They ask by name:
//! [`open_raw_for_crossing`]. A structural test below refuses a
//! direct `SidecarFlowStore::open` or `decode_flow_records` anywhere else in this crate's
//! non-test code.
//!
//! Every entry point resolves its root through [`super::plane::store_root`] once: the store a
//! linked worktree reads and writes is its main checkout's (placement design 2026-11-23 §2.3).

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
    /// The checkout the store was opened for, which a write names to the stranded-log notice.
    checkout: std::path::PathBuf,
}

impl LocalFlowStore {
    /// Open the device store for `root` ([`super::plane::store_root`]: a linked worktree's main
    /// checkout) exactly as [`SidecarFlowStore::open`] does (creating the log when it is absent and
    /// no feedback state exists).
    ///
    /// # Errors
    ///
    /// When the store cannot be opened.
    pub fn open(root: &Path) -> Result<Self> {
        Ok(Self {
            raw: open_at_store(root)?,
            checkout: root.to_path_buf(),
        })
    }

    /// Whether a log exists under `root`, without creating one (see [`SidecarFlowStore::probe`]).
    ///
    /// # Errors
    ///
    /// When an existing log cannot be read.
    pub fn probe(root: &Path) -> Result<bool> {
        SidecarFlowStore::probe(&super::plane::store_root(root)?)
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
        super::plane::notice_stranded(&self.checkout);
        // The transaction's coordination lock is the store's first write when the log already
        // exists, so a sandbox refuses here; it is the same refusal as the open's.
        let raw = self.raw.transaction().map_err(|error| {
            match super::plane::store_root(&self.checkout) {
                Ok(store) => super::plane::unwritable(&self.checkout, &store, error),
                Err(_) => error,
            }
        })?;
        Ok(LocalFlowTransaction { raw })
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
        super::plane::notice_stranded(&self.checkout);
        self.raw.append(record)
    }

    fn append_batch(&mut self, records: Vec<FlowRecord>) -> Result<Vec<Cid>> {
        super::plane::notice_stranded(&self.checkout);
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
    /// The same locked snapshot, for station crossing to check which records have
    /// already been enveloped before a landing request references their CIDs.
    pub(super) fn records_for_crossing(&self) -> Result<Vec<(Cid, FlowRecord)>> {
        self.raw.records()
    }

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
    Ok(local_records(decode_for_crossing(contents)?))
}

/// Decode one captured ledger, separating transport before local reconciliation sees it.
pub(crate) fn decode_with_crossings(
    contents: &str,
    envelopes: &mut Vec<(Cid, FlowRecord)>,
) -> Result<Vec<(Cid, FlowRecord)>> {
    let mut local = Vec::new();
    for row in decode_for_crossing(contents)? {
        if is_envelope_record(&row.1) {
            envelopes.push(row);
        } else {
            local.push(row);
        }
    }
    Ok(local)
}

/// Decode an in-memory snapshot without opening a store or creating a missing ledger.
/// Only crossing projections may inspect this view. Local evidence must use `decode`.
pub(super) fn decode_for_crossing(contents: &str) -> Result<Vec<(Cid, FlowRecord)>> {
    elohim_epr_rea::decode_flow_records(contents)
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

/// What [`local_text_within`] read.
#[derive(Debug)]
pub enum Bounded {
    /// The local records' lines, within the budget, and the transport bytes beside them.
    Within(LocalText),
    /// The local records reached past the budget; reading stopped there.
    Over,
}

/// The local records of the flow log as text, read line by line and stopped as soon as the local
/// bytes pass `budget`: the physical log is never decoded whole first, and transport bytes (crossing
/// envelopes) never count against the budget (confirm review of the Phase B fixes).
///
/// The end of the log is captured once, under the store's shared lock, exactly as the store's own
/// prefix reader captures it: an append holds the exclusive lock for its whole batch, so that end
/// is a batch boundary, and nothing appended after it is read (final review of 92d865561d). Inside
/// that prefix a line with no newline is damage, not an append in progress, and it is refused as
/// the native decoder refuses it. Each line is classified before the budget applies, so a
/// transport line, however long, never makes the read `Over`. `None` when the log is absent; never
/// creates one.
///
/// # Errors
///
/// When the log cannot be read, shrinks while it is read, ends in an unterminated line, or a line
/// does not decode.
pub fn local_text_within(root: &Path, budget: u64) -> Result<Option<Bounded>> {
    use std::io::{BufRead as _, Read as _};
    // Neither the store's probe nor its open: the probe reads the whole log, and the open creates
    // an absent one.
    let file = match std::fs::File::open(super::plane::flows_path(root)?) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    file.lock_shared()?;
    let end = file.metadata().map(|metadata| metadata.len());
    file.unlock()?;
    let end = end?;
    let mut reader = std::io::BufReader::new(file.take(end));
    let mut text = Vec::new();
    let mut transport_bytes = 0u64;
    let mut consumed = 0u64;
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line)?;
        if read == 0 {
            break;
        }
        consumed += read as u64;
        if !line.ends_with(b"\n") {
            return Err(elohim_epr_rea::FabricError::Decode(
                "unterminated record log".into(),
            ));
        }
        let decoded = std::str::from_utf8(&line)
            .map_err(|error| elohim_epr_rea::FabricError::Decode(error.to_string()))?;
        let records = elohim_epr_rea::decode_flow_records(decoded)?;
        if !records.is_empty() && records.iter().all(|(_, record)| is_envelope_record(record)) {
            transport_bytes += line.len() as u64;
            continue;
        }
        if (text.len() + line.len()) as u64 > budget {
            return Ok(Some(Bounded::Over));
        }
        text.extend_from_slice(&line);
    }
    if consumed != end {
        return Err(elohim_epr_rea::FabricError::Decode(
            "flow log shrank while reading an append-only prefix".into(),
        ));
    }
    let text = String::from_utf8(text)
        .map_err(|error| elohim_epr_rea::FabricError::Decode(error.to_string()))?;
    Ok(Some(Bounded::Within(LocalText {
        text,
        transport_bytes,
    })))
}

/// The device store's local records for the checkout at `root`, read without opening the store:
/// nothing is created, no coordination lock is taken, and an absent log reads as empty. Only a
/// check that writes nothing reads this way ([`super::note::check_note_dated`]); every write
/// reads the records it judges under its own transaction.
///
/// # Errors
///
/// When the log cannot be read or decoded.
pub fn read_records(root: &Path) -> Result<Vec<(Cid, FlowRecord)>> {
    match local_text_within(root, u64::MAX)? {
        Some(Bounded::Within(local)) => decode(&local.text),
        Some(Bounded::Over) => Err(elohim_epr_rea::FabricError::Decode(
            "flow log exceeds an unbounded read".into(),
        )),
        None => Ok(Vec::new()),
    }
}

/// The raw store, envelopes included. Only crossing (emission, repair, readings of what folded)
/// and peer transport (what the channel serves, folds and counts) read through this.
///
/// # Errors
///
/// When the store cannot be opened.
pub fn open_raw_for_crossing(root: &Path) -> Result<SidecarFlowStore> {
    super::plane::notice_stranded(root);
    open_at_store(root)
}

/// The one open of the sidecar: at the device store for `root` (placement design 2026-11-23
/// §2.3), a linked worktree's main checkout, never the worktree's own store. A refusal for
/// permission from a worktree names the sandbox cure.
fn open_at_store(root: &Path) -> Result<SidecarFlowStore> {
    let store = super::plane::store_root(root)?;
    SidecarFlowStore::open(&store).map_err(|error| super::plane::unwritable(root, &store, error))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// The forms that read the flow store around this boundary.
    const RAW_FORMS: [&str; 5] = [
        "SidecarFlowStore::open(",
        "decode_flow_records(",
        "SidecarFlowTransaction",
        "flow_contents(",
        // eprfs-peer's transport read is crate-private there; it is never a way around this view.
        "open_transport_store",
    ];

    /// The forms that name a flow-plane store's path or open one around [`super::super::plane`]
    /// (placement design 2026-11-23 §2.3): a linked worktree's flow, actor and feedback stores are
    /// its main checkout's, and only the plane resolves them.
    const PLANE_FORMS: [&str; 12] = [
        "\".eprfs/status/flows.jsonl\"",
        "\".eprfs/status/actors.jsonl\"",
        "\".eprfs/status/feedback\"",
        "\".eprfs/status/feedback.jsonl\"",
        "\".eprfs/status/feedback.lock\"",
        // A nested feedback path (`.eprfs/status/feedback/state.json`, ...).
        "\".eprfs/status/feedback/",
        // The feedback store's names joined onto a status directory.
        ".join(\"feedback.jsonl\")",
        ".join(\"feedback.lock\")",
        ".join(\"feedback\")",
        "SidecarActorStore::open(",
        "FeedbackStore::new(",
        "SidecarFlowStore::probe(",
    ];

    /// A path joined onto a root from one of the plane's relative names.
    fn joins_a_plane_name(code: &str) -> bool {
        code.contains(".join(")
            && [
                "FLOWS_REL)",
                "ACTORS_REL)",
                "FEEDBACK_DIR_REL)",
                "FEEDBACK_LOG_REL)",
                "FEEDBACK_LOCK_REL)",
                "FLOW_LOG_REL)",
            ]
            .iter()
            .any(|name| code.contains(name))
    }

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

    fn event(slots: &[&str], note: &str) -> elohim_epr_rea::FlowRecord {
        use elohim_epr_rea::{AgentRef, FlowEvent, FlowRecord, Magnitude, ReaVerb};
        FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("agent:fixture@test".into()),
            receiver: AgentRef("repo:fixture".into()),
            resource: crate::flow::body_cid(note),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "note".into(),
            },
            process: None,
            in_scope_of: crate::flow::body_cid("scope"),
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: "2026-12-13T00:00:00Z".into(),
            classified_as: slots.iter().map(|s| s.to_string()).collect(),
        })
    }

    /// Confirm review of the Phase B fixes: the budget is on local bytes only. Transport far past
    /// it never refuses, local bytes past it do, and an absent log is never created.
    #[test]
    fn the_bounded_local_read_counts_local_lines_only() {
        use elohim_epr_rea::FlowStore as _;
        let dir = tempfile::tempdir().unwrap();
        assert!(super::local_text_within(dir.path(), 1).unwrap().is_none());
        assert!(!dir.path().join(".eprfs/status/flows.jsonl").exists());
        let mut store = super::LocalFlowStore::open(dir.path()).unwrap();
        store.append(event(&["run:note"], "local")).unwrap();
        for n in 0..50 {
            store
                .append(event(
                    &[
                        "station:record",
                        "measure:station-record@1",
                        "via:did:key:z6MkB",
                    ],
                    &format!("transport {n}"),
                ))
                .unwrap();
        }
        let physical = std::fs::metadata(store.log_path()).unwrap().len();
        let Some(super::Bounded::Within(text)) =
            super::local_text_within(dir.path(), 4096).unwrap()
        else {
            panic!("one local line is within 4 KiB");
        };
        assert!(text.transport_bytes > 4096, "transport is past the budget");
        assert_eq!(text.local_bytes() + text.transport_bytes, physical);
        for n in 0..50 {
            store
                .append(event(&["run:note"], &format!("local {n}")))
                .unwrap();
        }
        assert!(matches!(
            super::local_text_within(dir.path(), 4096).unwrap(),
            Some(super::Bounded::Over)
        ));
    }

    /// Final review of 92d865561d: a torn tail inside the captured prefix is refused as the native
    /// decoder refuses it, and a transport line longer than the whole budget is classified first,
    /// so it never makes the read `Over`.
    #[test]
    fn a_torn_tail_refuses_and_a_long_transport_line_is_never_over() {
        use elohim_epr_rea::FlowStore as _;
        let dir = tempfile::tempdir().unwrap();
        let mut store = super::LocalFlowStore::open(dir.path()).unwrap();
        store.append(event(&["run:note"], "local")).unwrap();
        store
            .append(event(
                &[
                    "station:record",
                    "measure:station-record@1",
                    "via:did:key:z6MkB",
                    &"x".repeat(4096),
                ],
                "transport",
            ))
            .unwrap();
        let physical = std::fs::metadata(store.log_path()).unwrap().len();
        let local = match super::local_text_within(dir.path(), 1024).unwrap() {
            Some(super::Bounded::Within(text)) => text,
            other => panic!("a long transport line is not over a 1 KiB budget: {other:?}"),
        };
        assert!(local.transport_bytes > 4096);
        assert_eq!(local.local_bytes() + local.transport_bytes, physical);
        let mut log = std::fs::OpenOptions::new()
            .append(true)
            .open(store.log_path())
            .unwrap();
        std::io::Write::write_all(&mut log, b"{\"cid\":\"torn").unwrap();
        let refused = super::local_text_within(dir.path(), 1024).unwrap_err();
        assert!(
            refused.to_string().contains("unterminated record log"),
            "{refused}"
        );
    }

    /// Final review of 92d865561d: the read captures the log's end under the store's shared lock.
    /// While a writer holds the exclusive lock with half a line written, the read waits, then sees
    /// the whole batch; without the lock it would read a torn line.
    #[test]
    fn the_read_captures_its_end_at_a_batch_boundary() {
        use elohim_epr_rea::FlowStore as _;
        let dir = tempfile::tempdir().unwrap();
        let mut store = super::LocalFlowStore::open(dir.path()).unwrap();
        store.append(event(&["run:note"], "first")).unwrap();
        let path = store.log_path().to_path_buf();
        let line = {
            let scratch = tempfile::tempdir().unwrap();
            let mut other = super::LocalFlowStore::open(scratch.path()).unwrap();
            other.append(event(&["run:note"], "second")).unwrap();
            std::fs::read(other.log_path()).unwrap()
        };
        let mut writer = std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .unwrap();
        writer.lock().unwrap();
        let (head, tail) = line.split_at(line.len() / 2);
        std::io::Write::write_all(&mut writer, head).unwrap();
        let root = dir.path().to_path_buf();
        let reading = std::thread::spawn(move || super::local_text_within(&root, 1 << 20));
        std::thread::sleep(std::time::Duration::from_millis(200));
        std::io::Write::write_all(&mut writer, tail).unwrap();
        writer.unlock().unwrap();
        let Some(super::Bounded::Within(text)) = reading.join().unwrap().unwrap() else {
            panic!("two local lines are within 1 MiB");
        };
        assert_eq!(text.text.lines().count(), 2, "{}", text.text);
    }

    /// Every CLI reader goes through this module: no other non-test source opens or decodes the
    /// flow store directly (review of 592cddbc25, findings 1, 2 and 11), and no source outside
    /// `flow::plane` forms a flow, actor or feedback store path or opens one (placement design
    /// 2026-11-23 §2.3).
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
            let plane = rel == "flow/plane.rs";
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
                if !plane && RAW_FORMS.iter().any(|form| code.contains(form)) {
                    found.push(format!("{rel}:{}: {}", number + 1, code));
                }
                // A transition reader of a stranded log says so on its line.
                let marked = code.contains("// plane-raw: ");
                if !plane
                    && !marked
                    && (PLANE_FORMS.iter().any(|form| code.contains(form))
                        || joins_a_plane_name(code))
                {
                    found.push(format!("{rel}:{}: {}", number + 1, code));
                }
            }
        }
        assert!(
            found.is_empty(),
            "read the flow store through flow::ledger_view (or its named raw read), and form a \
             flow, actor or feedback path only through flow::plane:\n{}",
            found.join("\n")
        );
    }
}
