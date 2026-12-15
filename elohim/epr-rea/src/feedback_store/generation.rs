//! Two-slot, bounded replacement transactions. State activation is the sole commit point.
//! Every acknowledged generation is immutable. Recovery verifies the active hash before
//! retiring anything; uncommitted partial replacements are discarded only with a valid journal.
use super::{invalid, retention, Entry, FabricError, FeedbackStore, LockedLog, Result};
use crate::{atom_cid, feedback_capacity::Capacity, store::decode_flow_records};
use chrono::Utc;
use cid::Cid;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

const SENTINEL: &str = "feedback-format-v2: legacy writers must stop; use epr feedback\n";
// Existing algedonic state has at most two open keys; fixed identity strings and timestamps
// fit in this conservative transaction reservation, including its temporary replacement.
const SIGNAL_RESERVE: u64 = 16_384;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Checkpoint {
    version: u32,
    cid: String,
    active: u8,
    digest: String,
    bytes: u64,
    rejected_capture: u64,
    receipts: Vec<serde_json::Value>,
}
impl Checkpoint {
    fn address(&self) -> Result<String> {
        let mut value =
            serde_json::to_value(self).map_err(|e| FabricError::Encode(e.to_string()))?;
        value
            .as_object_mut()
            .ok_or_else(|| FabricError::Encode("checkpoint is not an object".into()))?
            .remove("cid");
        Ok(atom_cid(&value)?.to_string())
    }
    fn verify(&self) -> Result<()> {
        if self.version != 2 || self.active > 1 || self.cid != self.address()? {
            return invalid("unsupported or corrupt feedback checkpoint");
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Transaction {
    version: u32,
    old: Option<Checkpoint>,
    next: Checkpoint,
    legacy_digest: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapacityReport {
    pub policy: Capacity,
    pub retained_bytes: u64,
    pub total_managed_file_bytes: u64,
    pub control_bytes: u64,
    pub reclaimable_bytes: u64,
    pub protected_bytes: u64,
    pub selected_bytes: u64,
    pub rejected_capture: u64,
    pub at_capacity: bool,
    pub observation: Option<crate::AlgedonicEvidence>,
    pub waiting: Vec<String>,
    pub recent_receipts: Vec<serde_json::Value>,
    pub signal_state: Option<serde_json::Value>,
    pub history: &'static str,
}

fn dir(store: &FeedbackStore) -> PathBuf {
    store.root.join(".eprfs/status/feedback")
}
fn slot(d: &Path, active: u8) -> PathBuf {
    d.join(format!("generation-{active}.jsonl"))
}
fn capacity(store: &FeedbackStore) -> Result<&Capacity> {
    store.policy.capacity.as_ref().ok_or_else(|| {
        FabricError::InvalidFeedback("version-pinned capacity binding required".into())
    })
}
fn json_bytes<T: Serialize>(v: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|e| FabricError::Encode(e.to_string()))
}
fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|e| FabricError::Decode(e.to_string()))
}
fn digest(bytes: &[u8]) -> Result<String> {
    Ok(atom_cid(&bytes)?.to_string())
}
fn write_sync(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new().create_new(true).write(true).open(path)?;
    #[cfg(test)]
    if FAIL_AT.with(|s| {
        s.borrow().as_deref()
            == Some(&format!(
                "partial:{}",
                path.file_name().unwrap().to_string_lossy()
            ))
    }) {
        f.write_all(&bytes[..bytes.len() / 2])?;
        f.sync_all()?;
        return Err(std::io::Error::from(std::io::ErrorKind::StorageFull).into());
    }
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
fn sync(d: &Path) -> Result<()> {
    File::open(d)?.sync_all()?;
    Ok(())
}
fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > limit {
        return invalid("feedback file is not regular or exceeds declared allowance");
    }
    Ok(fs::read(path)?)
}
fn checkpoint(store: &FeedbackStore) -> Result<Checkpoint> {
    let c = capacity(store)?;
    if !dir(store).join("state.json").exists() {
        return invalid("capacity format not initialized; run migrate --legacy-writers-quiesced after stopping old writers");
    }
    let state: Checkpoint = parse(&read_bounded(
        &dir(store).join("state.json"),
        c.parameters.control_bytes,
    )?)?;
    state.verify()?;
    Ok(state)
}
fn decode(text: &str) -> Result<Vec<Entry>> {
    #[cfg(test)]
    GENERATION_DECODES.with(|count| count.set(count.get() + 1));
    super::decode(text)
}

// What the caller of `finish` has itself decoded and verified, in this process. Whatever it
// has not is read back and decoded in full; what it has is read back by length and digest.
#[derive(Clone, Copy)]
enum Verification {
    // Neither generation.
    Full,
    // The new generation only: recovery of an activated transaction, which has just decoded
    // it. The old generation was verified by the interrupted process and not by this one.
    NextOnly,
    // Both: an append's commit.
    PreviouslyVerified,
}

fn generation_bytes(store: &FeedbackStore, state: &Checkpoint) -> Result<Vec<u8>> {
    let bytes = read_bounded(
        &slot(&dir(store), state.active),
        capacity(store)?.parameters.active_bytes,
    )?;
    if state.bytes != bytes.len() as u64 || state.digest != digest(&bytes)? {
        return invalid("feedback generation integrity mismatch; no reclamation permitted");
    }
    Ok(bytes)
}
fn verified_contents(store: &FeedbackStore, state: &Checkpoint) -> Result<(String, Vec<Entry>)> {
    let bytes = generation_bytes(store, state)?;
    let text = String::from_utf8(bytes).map_err(|e| FabricError::Decode(e.to_string()))?;
    if !text.is_empty() && !text.ends_with('\n') {
        return invalid("unterminated feedback generation");
    }
    let entries = decode(&text)?;
    Ok((text, entries))
}
fn contents(store: &FeedbackStore, state: &Checkpoint) -> Result<String> {
    verified_contents(store, state).map(|(text, _)| text)
}
fn active_contents(store: &FeedbackStore) -> Result<(Checkpoint, String, Vec<Entry>)> {
    let state = checkpoint(store)?;
    let (text, entries) = verified_contents(store, &state)?;
    Ok((state, text, entries))
}
pub(super) fn read(store: &FeedbackStore) -> Result<Vec<Entry>> {
    verified_contents(store, &checkpoint(store)?).map(|(_, entries)| entries)
}

fn accounting(store: &FeedbackStore) -> Result<(u64, u64)> {
    let c = capacity(store)?;
    let mut total = 0u64;
    let mut control = 0u64;
    let d = dir(store);
    if d.exists() {
        for file in fs::read_dir(&d)? {
            let file = file?;
            let name = file.file_name();
            let name = name.to_string_lossy();
            let m = fs::symlink_metadata(file.path())?;
            if !m.is_file() {
                return invalid("unknown feedback-owned filesystem entry; accounting unmeasured");
            }
            if !([
                "generation-0.jsonl",
                "generation-1.jsonl",
                "state.json",
                "state.next",
                "transaction.json",
                "transaction.next",
                "legacy.next",
                "signal.json",
                "signal.json.lock",
            ]
            .contains(&name.as_ref())
                || (name.starts_with("signal.json.") && name.ends_with(".tmp")))
            {
                return invalid("unknown feedback-owned file; explicit review required");
            }
            if name == "signal.json" {
                let value: serde_json::Value =
                    parse(&read_bounded(&file.path(), SIGNAL_RESERVE / 2)?)?;
                if value["bound_ref"].as_str().is_none() || !value["open"].is_array() {
                    return invalid("capacity signal state corrupt; measurement unknown");
                }
            }
            total = total
                .checked_add(m.len())
                .ok_or_else(|| FabricError::InvalidFeedback("accounting overflow".into()))?;
            if !name.starts_with("generation-") {
                control += m.len();
            }
        }
    }
    for name in ["feedback.lock", "feedback.jsonl"] {
        let path = store.root.join(".eprfs/status").join(name);
        match fs::symlink_metadata(path) {
            Ok(m) if m.is_file() => {
                total += m.len();
                if name == "feedback.lock" || m.len() == SENTINEL.len() as u64 {
                    control += m.len();
                }
            }
            Ok(_) => return invalid("feedback legacy/control path is not a regular file"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    if total > c.parameters.total_bytes || control > c.parameters.control_bytes {
        return invalid(
            "managed feedback footprint exceeds resolved capacity; no implicit enlargement",
        );
    }
    Ok((total, control))
}
fn flow_refs(store: &FeedbackStore) -> Result<BTreeSet<Cid>> {
    #[cfg(test)]
    FLOW_READS.with(|count| count.set(count.get() + 1));
    let path = store.root.join(".eprfs/status/flows.jsonl");
    let log = LockedLog::shared(&path).map_err(|e| {
        FabricError::InvalidFeedback(format!("native reference information unavailable: {e}"))
    })?;
    let records = decode_flow_records(&log.contents()?)?;
    let mut refs = BTreeSet::new();
    for (cid, record) in records {
        refs.insert(cid);
        retention::references(
            &serde_json::to_value(record).map_err(|e| FabricError::Encode(e.to_string()))?,
            &mut refs,
        );
    }
    Ok(refs)
}
fn selection(
    store: &FeedbackStore,
    text: &str,
    incoming: &BTreeSet<Cid>,
    reserved_bytes: u64,
) -> Result<retention::Selection> {
    selection_with_entries(store, text, &decode(text)?, incoming, reserved_bytes)
}
fn selection_with_entries(
    store: &FeedbackStore,
    text: &str,
    entries: &[Entry],
    incoming: &BTreeSet<Cid>,
    reserved_bytes: u64,
) -> Result<retention::Selection> {
    retention::select(
        entries,
        &text.split_inclusive('\n').collect::<Vec<_>>(),
        capacity(store)?,
        retention::FlowKnowledge::Known(&flow_refs(store)?),
        Utc::now(),
        incoming,
        reserved_bytes,
    )
}

impl FeedbackStore {
    /// Read-only: pending transitions are reported, never retired by inspection.
    pub fn capacity(&self) -> Result<CapacityReport> {
        let _guard = self.coordinate(false)?;
        report(self)
    }
    pub fn reclaim(&self, dry_run: bool) -> Result<CapacityReport> {
        if dry_run {
            return self.capacity();
        }
        let _guard = self.coordinate(true)?;
        recover(self)?;
        observe(self)?;
        let state = checkpoint(self)?;
        let text = contents(self, &state)?;
        let chosen = selection(self, &text, &BTreeSet::new(), 0)?;
        if !chosen.selected.is_empty() {
            let kept: String = text
                .split_inclusive('\n')
                .enumerate()
                .filter(|(i, _)| !chosen.selected.contains(i))
                .map(|(_, s)| s)
                .collect();
            let mut next = state.clone();
            receipt(self, &mut next, &text, &kept, chosen.selected.len())?;
            commit(self, Some(state), next, kept.as_bytes(), None)?;
        }
        observe(self)?;
        report(self)
    }
    /// Explicit format cutover. Caller must stop old binaries; a poison-pill legacy log makes
    /// their next append refuse. Old atoms are copied byte-for-byte, then the old copy is removed.
    pub fn migrate(&self, legacy_writers_quiesced: bool) -> Result<CapacityReport> {
        if !legacy_writers_quiesced {
            return invalid("migration requires --legacy-writers-quiesced");
        }
        self.prepare_generation(true)
    }

    /// Worktree preparation may establish a new store or inspect an existing
    /// checkpoint. Only explicit offline migration can consume a legacy log.
    pub fn initialize(&self) -> Result<CapacityReport> {
        self.prepare_generation(false)
    }

    fn prepare_generation(&self, offline: bool) -> Result<CapacityReport> {
        let _guard = self.coordinate(true)?;
        let c = capacity(self)?;
        if dir(self).join("state.json").try_exists()? {
            if offline {
                recover(self)?;
            }
            return report(self);
        }
        if !offline
            && (self
                .root
                .join(".eprfs/status/feedback.jsonl")
                .try_exists()?
                || dir(self).try_exists()?)
        {
            return invalid("existing feedback needs inspection and explicit offline migration");
        }
        fs::create_dir_all(dir(self))?;
        recover(self)?;
        let legacy = crate::sidecar::open_log(&self.root, "feedback.jsonl")?;
        let log = LockedLog::exclusive(&legacy)?;
        let text = log.contents_bounded(c.parameters.active_bytes)?;
        // Also check under the writer lock if a legacy writer raced first use.
        if !offline && !text.is_empty() {
            return invalid("legacy writer raced feedback initialization");
        }
        decode(&text)?;
        accounting(self)?;
        let references = self.root.join(".eprfs/status/flows.jsonl");
        if !references.exists() {
            if !text.is_empty() {
                return invalid("legacy evidence has no native reference log; restore reference information before migration");
            }
            // A new, empty feedback store has no retained evidence to reference. Establish
            // its empty native log once; absence after cutover is unknown, never an empty set.
            crate::sidecar::open_log(&self.root, "flows.jsonl")?;
            File::open(&references)?.sync_all()?;
            sync(&self.root.join(".eprfs/status"))?;
        }
        flow_refs(self)?;
        let state = Checkpoint {
            version: 2,
            cid: String::new(),
            active: 0,
            digest: String::new(),
            bytes: 0,
            rejected_capture: 0,
            receipts: vec![],
        };
        commit(
            self,
            None,
            state,
            text.as_bytes(),
            Some(digest(text.as_bytes())?),
        )?;
        drop(log);
        report(self)
    }
}

fn report(store: &FeedbackStore) -> Result<CapacityReport> {
    let state = checkpoint(store)?;
    let text = contents(store, &state)?;
    let (total, control) = accounting(store)?;
    let chosen = selection(store, &text, &BTreeSet::new(), 0)?;
    let c = capacity(store)?;
    let mut waiting = chosen.waiting;
    if dir(store).join("transaction.json").exists() {
        waiting.push("interrupted transaction awaits next mutating command".into());
    }
    if state.bytes > c.target() && chosen.selected_bytes == 0 {
        waiting.push("insufficient eligible evidence; pressure retained".into());
    }
    Ok(CapacityReport {
        policy: c.clone(), retained_bytes: state.bytes, total_managed_file_bytes: total,
        control_bytes: control, reclaimable_bytes: chosen.reclaimable_bytes, protected_bytes: chosen.protected_bytes,
        selected_bytes: chosen.selected_bytes, rejected_capture: state.rejected_capture,
        at_capacity: state.bytes >= c.parameters.active_bytes,
        observation: crate::fold::level_evidence(&c.policy_cid.parse().map_err(|_| FabricError::InvalidFeedback("invalid policy CID".into()))?, &c.bound()?, state.bytes as f64),
        waiting, recent_receipts: state.receipts,
        signal_state: if dir(store).join("signal.json").exists() {
            Some(parse(&read_bounded(&dir(store).join("signal.json"), SIGNAL_RESERVE/2)?)?)
        } else { None },
        history: "Deduplication and exact lookup cover retained records only. Reclaimed records are permanently unknown; receipts are a bounded recent window, not a tombstone ledger.",
    })
}

fn receipt(
    store: &FeedbackStore,
    state: &mut Checkpoint,
    before: &str,
    after: &str,
    count: usize,
) -> Result<()> {
    let c = capacity(store)?;
    state.receipts.push(
        json!({"policyCid":c.policy_cid,"at":Utc::now().to_rfc3339(),
        "beforeBytes":before.len(),"afterBytes":after.len(),"removedRecords":count,
        "beforeDigest":digest(before.as_bytes())?,"afterDigest":digest(after.as_bytes())?}),
    );
    let drop = state
        .receipts
        .len()
        .saturating_sub(c.parameters.recent_receipts);
    state.receipts.drain(..drop);
    Ok(())
}

pub(super) fn append(store: &FeedbackStore, entry: Entry, line: String) -> Result<Cid> {
    if !dir(store).join("state.json").exists() {
        return invalid(
            "feedback capacity format requires explicit migrate --legacy-writers-quiesced",
        );
    }
    let (state, text, entries) = match recover_active(store)? {
        Some(active) => active,
        None => active_contents(store)?,
    };
    for old in &entries {
        if old.cid == entry.cid {
            return Ok(old.cid);
        }
        if let (super::Feedback::Occurrence(a), super::Feedback::Occurrence(b)) =
            (&old.record, &entry.record)
        {
            if a.source == b.source {
                let mut b = b.clone();
                b.observed_at.clone_from(&a.observed_at);
                if *a == b {
                    if entry.protected == Some(true) && old.protected != Some(true) {
                        return invalid("retry cannot change retained protection; author a protection evidence link");
                    }
                    return Ok(old.cid);
                }
                return invalid("source identity already retained with different evidence");
            }
        }
    }
    super::validate_links(&entries, &entry.record)?;
    let c = capacity(store)?;
    let mut next = state.clone();
    if line.len() as u64 + 1 > c.parameters.record_bytes {
        next.rejected_capture = next.rejected_capture.saturating_add(1);
        commit_verified(store, Some(state), next, text.as_bytes())?;
        return invalid("feedback record retention limit; retained evidence preserved");
    }
    let mut kept = None;
    let mut incoming = BTreeSet::new();
    retention::references(
        &serde_json::to_value(&entry.record).map_err(|e| FabricError::Encode(e.to_string()))?,
        &mut incoming,
    );
    let may_reclaim = if c.bound()?.approached_by(text.len() as f64)
        || text.len() as u64 + line.len() as u64 + 1 > c.parameters.active_bytes
    {
        // Unconsulted waives protection from unknown references and flow references
        // to entries; knowing the flow log can only add protection. If it selects
        // nothing, a real selection over the same entries, lines, capacity, incoming
        // set and reservation at the same instant would select nothing or refuse for
        // the flow log, so it is skipped: append neither reads the log nor waits for
        // its lock, and does not notice a missing or undecodable log. "Selects nothing"
        // includes the taking loop's initial break (nothing needs taking), not just
        // no eligible groups. Otherwise the real selection runs at its own, later
        // instant and alone decides what is removed. A group eligible on every ground
        // except the flow log (an entry it references, or an outside reference it does
        // not hold) still makes every append above the trigger run both selections
        // and read the log, removing nothing.
        let possible = retention::select(
            &entries,
            &text.split_inclusive('\n').collect::<Vec<_>>(),
            c,
            retention::FlowKnowledge::Unconsulted,
            Utc::now(),
            &incoming,
            line.len() as u64 + 1,
        )?;
        !possible.selected.is_empty()
    } else {
        false
    };
    if may_reclaim {
        let chosen =
            selection_with_entries(store, &text, &entries, &incoming, line.len() as u64 + 1)?;
        if !chosen.selected.is_empty() {
            let survivors: String = text
                .split_inclusive('\n')
                .enumerate()
                .filter(|(i, _)| !chosen.selected.contains(i))
                .map(|(_, s)| s)
                .collect();
            receipt(store, &mut next, &text, &survivors, chosen.selected.len())?;
            kept = Some(survivors);
        }
    }
    let reclaimed = kept.is_some();
    let mut kept = kept.unwrap_or(text);
    // Exactly fitting writes remain admissible even though Bound signals at capacity.
    if kept.len() as u64 + line.len() as u64 + 1 > c.parameters.active_bytes {
        next.rejected_capture = next.rejected_capture.saturating_add(1);
        if reclaimed {
            commit(store, Some(state), next, kept.as_bytes(), None)?;
        } else {
            commit_verified(store, Some(state), next, kept.as_bytes())?;
        }
        observe(store)?;
        return invalid("feedback store retention limit; protected evidence preserved");
    }
    let prefix_len = kept.len();
    kept.push_str(&line);
    kept.push('\n');
    // Decoding is a fold over lines in which a line is checked against the entries before
    // it. Without reclamation the prefix is the text verified above, byte for byte, so
    // decoding the result is that verification plus the check of the one new line: it is
    // read from the tail of the buffer about to be written and the fold is continued over
    // it from the verified entries, by the same code that decodes a generation: its address
    // and policy are verified, and its links are checked against those entries.
    // Removing records can remove a link's target, so survivors plus the new line
    // still get the whole check.
    if reclaimed {
        decode(&kept)?;
    } else {
        super::decode_onto(entries, &kept[prefix_len..])?;
    }
    commit_verified(store, Some(state), next, kept.as_bytes())?;
    // Capture has committed. Signal failure is visible at capacity inspection, but must not
    // turn an acknowledged producer result into failure or recursively capture itself.
    if let Err(e) = observe(store) {
        eprintln!("feedback capacity signal unmeasured: {e}");
    }
    Ok(entry.cid)
}

fn commit(
    store: &FeedbackStore,
    old: Option<Checkpoint>,
    next: Checkpoint,
    bytes: &[u8],
    legacy_digest: Option<String>,
) -> Result<()> {
    commit_with(store, old, next, bytes, legacy_digest, Verification::Full)
}
// For an append whose bytes are a generation this process verified: unchanged active text,
// that text plus one checked line, or survivors plus a new line decoded together in full.
fn commit_verified(
    store: &FeedbackStore,
    old: Option<Checkpoint>,
    next: Checkpoint,
    bytes: &[u8],
) -> Result<()> {
    commit_with(
        store,
        old,
        next,
        bytes,
        None,
        Verification::PreviouslyVerified,
    )
}
fn commit_with(
    store: &FeedbackStore,
    old: Option<Checkpoint>,
    mut next: Checkpoint,
    bytes: &[u8],
    legacy_digest: Option<String>,
    verification: Verification,
) -> Result<()> {
    let d = dir(store);
    let c = capacity(store)?;
    next.active = old.as_ref().map_or(0, |s| 1 - s.active);
    next.bytes = bytes.len() as u64;
    next.digest = digest(bytes)?;
    if next.bytes > c.parameters.active_bytes || next.bytes > c.parameters.replacement_bytes {
        return invalid("replacement generation exceeds declared reserve");
    }
    let obsolete = next
        .receipts
        .len()
        .saturating_sub(c.parameters.recent_receipts);
    next.receipts.drain(..obsolete);
    next.cid = next.address()?;
    let txn = Transaction {
        version: 2,
        old,
        next: next.clone(),
        legacy_digest,
    };
    let journal = json_bytes(&txn)?;
    let state = json_bytes(&next)?;
    let (total, control) = accounting(store)?;
    let metadata =
        journal.len() as u64 + state.len() as u64 + SENTINEL.len() as u64 + SIGNAL_RESERVE;
    if control + metadata > c.parameters.control_bytes
        || total + metadata + bytes.len() as u64 > c.parameters.total_bytes
    {
        return invalid("insufficient declared transaction reserve; evidence preserved");
    }
    write_sync(&d.join("transaction.next"), &journal)?;
    fs::rename(d.join("transaction.next"), d.join("transaction.json"))?;
    sync(&d)?;
    fault("journal")?;
    write_sync(&slot(&d, next.active), bytes)?;
    fault("generation")?;
    write_sync(&d.join("state.next"), &state)?;
    fault("checkpoint")?;
    fs::rename(d.join("state.next"), d.join("state.json"))?;
    fault("activate")?;
    sync(&d)?;
    fault("directory")?;
    finish(store, &txn, verification)?;
    Ok(())
}

fn recover(store: &FeedbackStore) -> Result<()> {
    recover_active(store).map(|_| ())
}
// Share the no-journal verification with append. Pending recovery keeps every
// original check, then append verifies the resulting active generation separately.
fn recover_active(store: &FeedbackStore) -> Result<Option<(Checkpoint, String, Vec<Entry>)>> {
    let d = dir(store);
    let c = capacity(store)?;
    accounting(store)?;
    let path = d.join("transaction.json");
    if !path.exists() {
        let active = if d.join("state.json").exists() {
            Some(active_contents(store)?)
        } else {
            let legacy = store.root.join(".eprfs/status/feedback.jsonl");
            if legacy.exists() {
                decode(
                    std::str::from_utf8(&read_bounded(&legacy, c.parameters.active_bytes)?)
                        .map_err(|e| FabricError::Decode(e.to_string()))?,
                )?;
            }
            None
        };
        // This journal was never activated; no generation has been touched yet.
        remove(&d.join("transaction.next"))?;
        if d.exists() {
            for file in fs::read_dir(&d)? {
                let file = file?;
                let name = file.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("signal.json.") && name.ends_with(".tmp") {
                    remove(&file.path())?;
                }
            }
        }
        return Ok(active);
    }
    let txn: Transaction = parse(&read_bounded(&path, c.parameters.control_bytes)?)?;
    if txn.version != 2
        || txn.next.active > 1
        || txn
            .old
            .as_ref()
            .is_some_and(|s| s.active > 1 || s.active == txn.next.active)
    {
        return invalid("unsupported or corrupt feedback transaction");
    }
    txn.next.verify()?;
    if let Some(old) = &txn.old {
        old.verify()?;
    }
    let current = if d.join("state.json").exists() {
        Some(checkpoint(store)?)
    } else {
        None
    };
    if current.as_ref().is_some_and(|s| s.cid == txn.next.cid) {
        // `contents` decodes the activated generation in full, here, in this process.
        // `finish` then proves the slot still holds those bytes by length and digest
        // and does not decode them a second time. The old generation is another matter: the
        // interrupted process verified it, this one has not, so it is decoded in full before
        // it is removed, as it always was.
        contents(store, &txn.next)?;
        finish(store, &txn, Verification::NextOnly)?;
    } else {
        match (&current, &txn.old) {
            (Some(a), Some(b)) if a.cid == b.cid => {
                contents(store, a)?;
            }
            (None, None) => {
                let legacy = read_bounded(
                    &store.root.join(".eprfs/status/feedback.jsonl"),
                    c.parameters.active_bytes,
                )?;
                if Some(digest(&legacy)?) != txn.legacy_digest {
                    return invalid("legacy migration source changed");
                }
                decode(
                    std::str::from_utf8(&legacy).map_err(|e| FabricError::Decode(e.to_string()))?,
                )?;
            }
            _ => return invalid("feedback transaction does not join active checkpoint"),
        }
        remove(&slot(&d, txn.next.active))?;
        remove(&d.join("state.next"))?;
        remove(&path)?;
        sync(&d)?;
    }
    Ok(None)
}
fn finish(store: &FeedbackStore, txn: &Transaction, verification: Verification) -> Result<()> {
    let d = dir(store);
    match verification {
        Verification::Full => {
            contents(store, &txn.next)?;
        }
        Verification::NextOnly | Verification::PreviouslyVerified => {
            generation_bytes(store, &txn.next)?;
        }
    }
    if let Some(old) = &txn.old {
        if slot(&d, old.active).exists() {
            match verification {
                Verification::Full | Verification::NextOnly => {
                    contents(store, old)?;
                }
                Verification::PreviouslyVerified => {
                    // Detect changes since the initial verification even in the obsolete
                    // slot. Matching bytes need no second semantic check.
                    generation_bytes(store, old)?;
                }
            }
            remove(&slot(&d, old.active))?;
        }
    }
    if let Some(expected) = &txn.legacy_digest {
        let path = store.root.join(".eprfs/status/feedback.jsonl");
        let legacy = fs::read(&path)?;
        if legacy != SENTINEL.as_bytes() {
            if digest(&legacy)? != *expected {
                return invalid("legacy source changed during cutover");
            }
            let pending = d.join("legacy.next");
            if pending.exists() {
                remove(&pending)?;
            }
            write_sync(&pending, SENTINEL.as_bytes())?;
            fs::rename(pending, path)?;
            sync(&store.root.join(".eprfs/status"))?;
        }
    }
    sync(&d)?;
    fault("retire")?;
    remove(&d.join("transaction.json"))?;
    sync(&d)?;
    Ok(())
}

fn observe(store: &FeedbackStore) -> Result<()> {
    use elohim_epr::algedonic::{AlgedonicLatch, Hysteresis, LatchConfig, LatchSense, Reading};
    let c = capacity(store)?;
    let d = dir(store);
    let state = checkpoint(store)?;
    let (total, control) = accounting(store)?;
    if total + SIGNAL_RESERVE > c.parameters.total_bytes
        || control + SIGNAL_RESERVE > c.parameters.control_bytes
    {
        return invalid("capacity signal control reserve unavailable");
    }
    let path = d.join("signal.json");
    // A changed policy is a different bound. Preserve old identities in receipts/atoms;
    // the bounded current signal state is rebuilt for the newly selected bound.
    if path.exists() {
        let value: serde_json::Value = parse(&read_bounded(&path, SIGNAL_RESERVE / 2)?)?;
        if value["bound_ref"].as_str() != Some(&c.policy_cid) {
            remove(&path)?;
        }
    }
    let map = |e: elohim_epr::EprError| FabricError::InvalidFeedback(e.to_string());
    let mut latch = AlgedonicLatch::open(
        LatchConfig {
            declarer: "local-feedback".into(),
            target: c.policy_cid.clone(),
            bound_ref: c.policy_cid.clone(),
            limit: c.parameters.active_bytes as f64,
            sense: LatchSense::Ceiling,
            hysteresis: Hysteresis {
                threshold_pct: f64::from(c.parameters.trigger_percent),
                reset_pct: f64::from(c.parameters.reset_percent),
                dwell_s: c.parameters.dwell_seconds,
            },
        },
        path,
    )
    .map_err(map)?;
    let now = Utc::now();
    let reading = Reading::Closed {
        cause_ref: &state.digest,
    };
    latch
        .observe(state.bytes as f64, now, reading)
        .map_err(map)?;
    // The native latch requires a fresh witnessed reading after reopen, including zero dwell.
    latch
        .observe(state.bytes as f64, now, reading)
        .map_err(map)?;
    if let Some(warning) = latch.take_durability_warning() {
        return invalid(&warning);
    }
    Ok(())
}

#[cfg(not(test))]
fn fault(_stage: &str) -> Result<()> {
    Ok(())
}
#[cfg(test)]
thread_local! { static FAIL_AT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
thread_local! { static GENERATION_DECODES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
thread_local! { static FLOW_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
fn fault(stage: &str) -> Result<()> {
    if FAIL_AT.with(|f| f.borrow().as_deref() == Some(stage)) {
        return Err(std::io::Error::from(std::io::ErrorKind::StorageFull).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::{Feedback, Occurrence, Outcome, Policy, Source};

    fn setup() -> (tempfile::TempDir, FeedbackStore) {
        let root = tempfile::tempdir().unwrap();
        let mut policy:Policy=parse(br#"{"id":"fixture@2","authority":"operator-test","participant":null,"producers":["brit"],"automaticCapture":true,"deliberateEvidence":true,"response":"report","sharing":"separately-authorized"}"#).unwrap();
        let p = json!({"totalBytes":180000,"activeBytes":50000,"replacementBytes":50000,"controlBytes":80000,
            "recordBytes":10000,"triggerPercent":85,"resetPercent":70,"routineDays":7,"resolvedDays":30,
            "recentReceipts":2,"dwellSeconds":0});
        policy.capacity=Some(Capacity::resolve("fixture@1".into(),json!({"id":"fixture","version":1,
            "established_by":"operator-test","binding":"binding-local", "permits":["reclaim-eligible-feedback"], "parameter-bounds":{"routineDays":{"min":7},"resolvedDays":{"min":30},"controlBytes":{"min":65536},"recentReceipts":{"min":1,"max":32}},"why":"test","scope":{"path":".eprfs/status/feedback"},
            "measure":p,"permitted-local-parameters":[]}),json!({})).unwrap());
        let store = FeedbackStore::new(root.path(), policy).unwrap();
        store.migrate(true).unwrap();
        (root, store)
    }
    fn record(run: &str) -> Feedback {
        Feedback::Occurrence(Occurrence {
            source: Source {
                producer: "brit".into(),
                run: run.into(),
                item: "status".into(),
            },
            observed_at: "2020-01-01T00:00:00Z".into(),
            participant: None,
            subject: "status".into(),
            outcome: Outcome::Passed,
            count: 1,
            duration_ms: None,
            impact: None,
            message: None,
            detail: json!(null),
        })
    }
    #[test]
    fn feedback_unreclaimed_append_verifies_the_generation_once() {
        let (_root, store) = setup();
        let mut expected = Vec::new();
        for run in ["first", "second", "third"] {
            expected.push(store.append(record(run), false).unwrap());
        }
        GENERATION_DECODES.with(|count| count.set(0));
        expected.push(store.append(record("fourth"), false).unwrap());
        assert_eq!(GENERATION_DECODES.with(|count| count.get()), 1);
        let actual: Vec<_> = store
            .read()
            .unwrap()
            .iter()
            .map(|entry| entry.cid)
            .collect();
        assert_eq!(actual, expected);
    }

    // Fixed serialized lengths keep the capacity arms independent of policy/record overhead.
    fn sized_record(store: &FeedbackStore, run: &str, bytes: usize, deliberate: bool) -> Feedback {
        let mut value = record(run);
        let mut padding = 0;
        // As in the capacity exact-fit test, changing a CID can change its JSON length.
        for attempt in 0..1000 {
            if let Feedback::Occurrence(o) = &mut value {
                o.source.run = format!("{run}-{attempt:04}");
                o.detail = json!("x".repeat(padding));
            }
            let entry =
                Entry::captured(store.policy.clone(), value.clone(), !deliberate, false).unwrap();
            let actual = serde_json::to_vec(&entry).unwrap().len() + 1;
            if actual == bytes {
                return value;
            }
            assert!(
                padding + bytes >= actual,
                "fixture overhead exceeds byte budget"
            );
            padding = padding + bytes - actual;
        }
        panic!("serialized fixture did not reach {bytes} bytes");
    }

    fn fill_above_trigger(store: &FeedbackStore) -> Vec<Cid> {
        let remaining = 45000 - checkpoint(store).unwrap().bytes as usize;
        let mut ids = Vec::new();
        for i in 0..5 {
            let bytes = remaining / 5 + if i == 4 { remaining % 5 } else { 0 };
            ids.push(
                store
                    .append(
                        sized_record(store, &format!("filler-{i}"), bytes, true),
                        true,
                    )
                    .unwrap(),
            );
        }
        assert_eq!(checkpoint(store).unwrap().bytes, 45000);
        ids
    }

    fn flow_line(id: &str) -> String {
        let record = crate::store::FlowRecord::Spec(crate::model::ProcessSpec {
            id: id.into(),
            version: 1,
            stages: vec![],
            edges: vec![],
        });
        format!(
            "{}\n",
            json!({"cid": record.cid().unwrap().to_string(), "record": record})
        )
    }

    #[test]
    fn append_above_trigger_without_eligible_groups_never_opens_even_a_large_or_missing_flow_log() {
        for missing in [false, true] {
            let (_root, store) = setup();
            let mut expected = fill_above_trigger(&store);
            let path = store.root.join(".eprfs/status/flows.jsonl");
            if missing {
                fs::remove_file(&path).unwrap();
            } else {
                let text: String = (0..1000).map(|i| flow_line(&format!("flow-{i}"))).collect();
                assert_eq!(decode_flow_records(&text).unwrap().len(), 1000);
                fs::write(&path, text).unwrap();
            }
            FLOW_READS.with(|count| count.set(0));
            expected.push(
                store
                    .append(sized_record(&store, "incoming", 2000, true), true)
                    .unwrap(),
            );
            assert_eq!(FLOW_READS.with(|count| count.get()), 0);
            assert_eq!(
                store
                    .read()
                    .unwrap()
                    .iter()
                    .map(|e| e.cid)
                    .collect::<Vec<_>>(),
                expected
            );
            let state = checkpoint(&store).unwrap();
            assert_eq!(state.bytes, 47000);
            assert_eq!(state.rejected_capture, 0);
            assert!(state.receipts.is_empty());
            assert_eq!(path.exists(), !missing);
        }
    }

    #[test]
    fn append_with_an_eligible_group_reads_flow_once_and_obeys_its_protection() {
        for protected_by_flow in [false, true] {
            let (_root, store) = setup();
            let eligible = store
                .append(sized_record(&store, "eligible", 2000, false), false)
                .unwrap();
            let mut expected = fill_above_trigger(&store);
            if protected_by_flow {
                fs::write(
                    store.root.join(".eprfs/status/flows.jsonl"),
                    flow_line(&eligible.to_string()),
                )
                .unwrap();
                expected.insert(0, eligible);
            }
            FLOW_READS.with(|count| count.set(0));
            expected.push(
                store
                    .append(sized_record(&store, "incoming", 2000, true), true)
                    .unwrap(),
            );
            assert_eq!(FLOW_READS.with(|count| count.get()), 1);
            assert_eq!(
                store
                    .read()
                    .unwrap()
                    .iter()
                    .map(|e| e.cid)
                    .collect::<Vec<_>>(),
                expected
            );
            let state = checkpoint(&store).unwrap();
            if protected_by_flow {
                assert!(state.receipts.is_empty());
                assert_eq!(state.bytes, 47000);
            } else {
                assert_eq!(state.receipts.len(), 1);
                assert_eq!(state.receipts[0]["removedRecords"], json!(1));
                assert_eq!(state.bytes, 45000);
            }
        }
    }

    #[test]
    fn append_reclaims_routine_evidence_just_past_its_age_limit_and_records() {
        let (_root, store) = setup();
        let days = capacity(&store).unwrap().parameters.routine_days;
        let mut value = sized_record(&store, "recently-eligible", 2000, false);
        if let Feedback::Occurrence(o) = &mut value {
            o.observed_at = (Utc::now() - chrono::Duration::days(i64::from(days) + 1)).to_rfc3339();
        }
        let eligible = store.append(value, false).unwrap();
        let eligible_bytes = checkpoint(&store).unwrap().bytes;
        let mut expected = fill_above_trigger(&store);
        let incoming = sized_record(&store, "incoming", 6000, true);
        // This append needs reclamation for room, not merely to lower pressure.
        assert!(45000 + 6000 > capacity(&store).unwrap().parameters.active_bytes);
        FLOW_READS.with(|count| count.set(0));
        expected.push(store.append(incoming, true).unwrap());
        assert_eq!(FLOW_READS.with(|count| count.get()), 1);
        let actual: Vec<_> = store.read().unwrap().iter().map(|e| e.cid).collect();
        assert!(!actual.contains(&eligible));
        assert_eq!(actual, expected);
        let state = checkpoint(&store).unwrap();
        assert_eq!(state.bytes, 51000 - eligible_bytes);
        assert_eq!(state.rejected_capture, 0);
        assert_eq!(state.receipts.len(), 1);
        assert_eq!(state.receipts[0]["removedRecords"], json!(1));
    }

    #[test]
    fn flow_protected_group_still_reads_the_flow_log_on_every_append() {
        let (_root, store) = setup();
        let eligible = store
            .append(sized_record(&store, "flow-protected", 2000, false), false)
            .unwrap();
        let mut expected = vec![eligible];
        expected.extend(fill_above_trigger(&store));
        fs::write(
            store.root.join(".eprfs/status/flows.jsonl"),
            flow_line(&eligible.to_string()),
        )
        .unwrap();
        let mut total_reads = 0;
        for (run, bytes) in [("first", 47000), ("second", 49000)] {
            let incoming = sized_record(&store, run, 2000, true);
            FLOW_READS.with(|count| count.set(0));
            expected.push(store.append(incoming, true).unwrap());
            let reads = FLOW_READS.with(|count| count.get());
            assert_eq!(reads, 1);
            total_reads += reads;
            let actual: Vec<_> = store.read().unwrap().iter().map(|e| e.cid).collect();
            assert_eq!(actual, expected);
            let state = checkpoint(&store).unwrap();
            assert_eq!(state.bytes, bytes);
            assert_eq!(state.rejected_capture, 0);
            assert!(state.receipts.is_empty());
        }
        assert_eq!(total_reads, 2);
    }

    #[test]
    fn append_keeps_incoming_references_in_the_real_selection() {
        let (_root, store) = setup();
        let referenced = store
            .append(sized_record(&store, "referenced", 2000, false), false)
            .unwrap();
        // The incoming reference alone would make the preliminary selection empty.
        // A second candidate forces consultation; the flow log protects that candidate.
        let flow_protected = store
            .append(sized_record(&store, "flow-protected", 2000, false), false)
            .unwrap();
        let mut expected = vec![referenced, flow_protected];
        expected.extend(fill_above_trigger(&store));
        fs::write(
            store.root.join(".eprfs/status/flows.jsonl"),
            flow_line(&flow_protected.to_string()),
        )
        .unwrap();
        let incoming = Feedback::Interpretation {
            occurrences: vec![referenced],
            author: "alice".into(),
            at: "2020-01-02T00:00:00Z".into(),
            summary: "experience".into(),
            objective: None,
        };
        FLOW_READS.with(|count| count.set(0));
        expected.push(store.append(incoming, true).unwrap());
        assert_eq!(FLOW_READS.with(|count| count.get()), 1);
        let actual: Vec<_> = store.read().unwrap().iter().map(|e| e.cid).collect();
        assert_eq!(actual, expected);
        let state = checkpoint(&store).unwrap();
        assert!(state.bytes > 45000);
        assert_eq!(state.rejected_capture, 0);
        assert!(state.receipts.is_empty());
    }

    #[test]
    fn append_without_eligible_groups_skips_undecodable_flow_and_records() {
        let (_root, store) = setup();
        let mut expected = fill_above_trigger(&store);
        let path = store.root.join(".eprfs/status/flows.jsonl");
        let undecodable = b"not a flow record\n";
        fs::write(&path, undecodable).unwrap();
        FLOW_READS.with(|count| count.set(0));
        expected.push(
            store
                .append(sized_record(&store, "incoming", 2000, true), true)
                .unwrap(),
        );
        assert_eq!(FLOW_READS.with(|count| count.get()), 0);
        let actual: Vec<_> = store.read().unwrap().iter().map(|e| e.cid).collect();
        assert_eq!(actual, expected);
        let state = checkpoint(&store).unwrap();
        assert_eq!(state.bytes, 47000);
        assert_eq!(state.rejected_capture, 0);
        assert!(state.receipts.is_empty());
        assert_eq!(fs::read(path).unwrap(), undecodable);
    }

    #[test]
    fn append_with_eligible_group_and_missing_flow_refuses_without_writes() {
        let (_root, store) = setup();
        store
            .append(sized_record(&store, "eligible", 2000, false), false)
            .unwrap();
        fill_above_trigger(&store);
        let path = store.root.join(".eprfs/status/flows.jsonl");
        fs::remove_file(&path).unwrap();
        let before = store.read().unwrap();
        let files = interrupted_files(&dir(&store));
        let rejected = checkpoint(&store).unwrap().rejected_capture;
        FLOW_READS.with(|count| count.set(0));
        let error = store
            .append(sized_record(&store, "incoming", 2000, true), true)
            .unwrap_err();
        assert!(error
            .to_string()
            .contains("native reference information unavailable"));
        assert_eq!(FLOW_READS.with(|count| count.get()), 1);
        // Flow acquisition fails before commit or observe: no replacement, journal,
        // receipt, rejection increment or signal update. The coordination lock exists.
        assert_eq!(interrupted_files(&dir(&store)), files);
        assert_eq!(store.read().unwrap(), before);
        assert_eq!(checkpoint(&store).unwrap().rejected_capture, rejected);
        assert!(!path.exists());
    }

    #[test]
    fn append_with_eligible_group_and_undecodable_flow_refuses_without_writes() {
        let (_root, store) = setup();
        store
            .append(sized_record(&store, "eligible", 2000, false), false)
            .unwrap();
        fill_above_trigger(&store);
        let path = store.root.join(".eprfs/status/flows.jsonl");
        let undecodable = b"not a flow record\n";
        fs::write(&path, undecodable).unwrap();
        let before = store.read().unwrap();
        let files = interrupted_files(&dir(&store));
        let rejected = checkpoint(&store).unwrap().rejected_capture;
        FLOW_READS.with(|count| count.set(0));
        let error = store
            .append(sized_record(&store, "incoming", 2000, true), true)
            .unwrap_err();
        assert!(matches!(error, FabricError::Decode(_)), "{error}");
        assert_eq!(FLOW_READS.with(|count| count.get()), 1);
        assert_eq!(interrupted_files(&dir(&store)), files);
        assert_eq!(store.read().unwrap(), before);
        assert_eq!(checkpoint(&store).unwrap().rejected_capture, rejected);
        assert_eq!(fs::read(path).unwrap(), undecodable);
    }

    #[test]
    fn append_without_room_or_eligible_groups_counts_rejection_despite_missing_flow() {
        let (_root, store) = setup();
        fill_above_trigger(&store);
        let path = store.root.join(".eprfs/status/flows.jsonl");
        fs::remove_file(&path).unwrap();
        let before = store.read().unwrap();
        let rejected = checkpoint(&store).unwrap().rejected_capture;
        FLOW_READS.with(|count| count.set(0));
        let error = store
            .append(sized_record(&store, "incoming", 9000, true), true)
            .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("feedback store retention limit"));
        assert!(message.contains("protected evidence preserved"));
        assert_eq!(FLOW_READS.with(|count| count.get()), 0);
        assert_eq!(store.read().unwrap(), before);
        let state = checkpoint(&store).unwrap();
        assert_eq!(state.rejected_capture, rejected + 1);
        assert_eq!(state.bytes, 45000);
        assert!(state.receipts.is_empty());
        assert!(!path.exists());
    }

    #[test]
    fn append_reads_flow_once_when_it_makes_an_unknown_reference_known() {
        use crate::feedback::Relation;
        for known in [false, true] {
            let (_root, store) = setup();
            let external = atom_cid(&"external").unwrap();
            let mut occurrences = Vec::new();
            for run in ["before", "recovered"] {
                let mut value = record(run);
                if let Feedback::Occurrence(o) = &mut value {
                    o.participant = Some("alice".into());
                }
                occurrences.push(store.append(value, true).unwrap());
            }
            store
                .append(
                    Feedback::Interpretation {
                        occurrences: occurrences.clone(),
                        author: "alice".into(),
                        at: "2020-01-01T00:00:00Z".into(),
                        summary: "experience".into(),
                        objective: Some(external.to_string()),
                    },
                    true,
                )
                .unwrap();
            store
                .append(
                    Feedback::EvidenceLink {
                        occurrence: occurrences[0],
                        evidence: occurrences[1],
                        relation: Relation::ExperiencedRecovery,
                        observer: "alice".into(),
                        at: "2020-01-02T00:00:00Z".into(),
                        outcome: Outcome::Passed,
                    },
                    true,
                )
                .unwrap();
            let group = store.read().unwrap();
            let mut expected = fill_above_trigger(&store);
            if known {
                fs::write(
                    store.root.join(".eprfs/status/flows.jsonl"),
                    flow_line(&external.to_string()),
                )
                .unwrap();
            } else {
                expected.splice(0..0, group.iter().map(|e| e.cid));
            }
            FLOW_READS.with(|count| count.set(0));
            expected.push(
                store
                    .append(sized_record(&store, "incoming", 2000, true), true)
                    .unwrap(),
            );
            assert_eq!(FLOW_READS.with(|count| count.get()), 1);
            assert_eq!(
                store
                    .read()
                    .unwrap()
                    .iter()
                    .map(|e| e.cid)
                    .collect::<Vec<_>>(),
                expected
            );
            let state = checkpoint(&store).unwrap();
            if known {
                assert_eq!(state.receipts.len(), 1);
                assert_eq!(state.receipts[0]["removedRecords"], json!(group.len()));
            } else {
                assert!(state.receipts.is_empty());
            }
        }
    }

    #[test]
    fn empty_unconsulted_selection_implies_empty_known_selection_for_every_protection_ground() {
        use crate::feedback::Relation;
        let (_root, store) = setup();
        let now = chrono::DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .to_utc();
        let external = atom_cid(&"external").unwrap();
        let captured = |value, automatic, protected| {
            Entry::captured(store.policy.clone(), value, automatic, protected).unwrap()
        };
        let mut cases = Vec::new();
        for ground in [
            "routine",
            "deliberate",
            "protected",
            "human",
            "message",
            "failed",
            "unknown",
            "young",
            "future",
            "invalid",
        ] {
            let mut value = record(ground);
            if let Feedback::Occurrence(o) = &mut value {
                match ground {
                    "human" => o.source.producer = "human".into(),
                    "message" => o.message = Some("narrative".into()),
                    "failed" => o.outcome = Outcome::Failed,
                    "unknown" => o.detail = json!(external.to_string()),
                    "young" => o.observed_at = "2025-12-31T00:00:00Z".into(),
                    "future" => o.observed_at = "2027-01-01T00:00:00Z".into(),
                    "invalid" => o.observed_at = "unknown".into(),
                    _ => {}
                }
            }
            cases.push(vec![captured(
                value,
                ground != "deliberate",
                ground == "protected",
            )]);
        }
        for relation in [
            Relation::Attempt,
            Relation::Workaround,
            Relation::VerifiedFix,
            Relation::AvailableRelease,
            Relation::ExperiencedRecovery,
            Relation::RoutineSuccess,
            Relation::Protected,
        ] {
            for at in [
                "2020-01-02T00:00:00Z",
                "2025-12-31T00:00:00Z",
                "2027-01-01T00:00:00Z",
                "unknown",
            ] {
                let occurrence = captured(record("linked"), false, false);
                let link = captured(
                    Feedback::EvidenceLink {
                        occurrence: occurrence.cid,
                        evidence: occurrence.cid,
                        relation,
                        observer: "alice".into(),
                        at: at.into(),
                        outcome: Outcome::Passed,
                    },
                    false,
                    false,
                );
                cases.push(vec![occurrence, link]);
            }
        }
        let occurrence = captured(record("commitment"), true, false);
        let link = captured(
            Feedback::CommitmentLink {
                occurrence: occurrence.cid,
                commitment: external,
            },
            false,
            false,
        );
        cases.push(vec![occurrence, link]);
        let occurrence = captured(record("interpretation"), true, false);
        let link = captured(
            Feedback::Interpretation {
                occurrences: vec![occurrence.cid],
                author: "alice".into(),
                at: "2020-01-01T00:00:00Z".into(),
                summary: "experience".into(),
                objective: None,
            },
            false,
            false,
        );
        cases.push(vec![occurrence, link]);
        let mut both_select = false;
        let mut only_unconsulted_selects = false;
        for entries in cases {
            let serialized: Vec<_> = entries
                .iter()
                .map(|e| format!("{}\n", serde_json::to_string(e).unwrap()))
                .collect();
            let lines: Vec<_> = serialized.iter().map(String::as_str).collect();
            let all: BTreeSet<_> = entries.iter().map(|e| e.cid).collect();
            for incoming in [BTreeSet::new(), all.clone()] {
                // Zero reservation exercises the initial break even with eligible groups;
                // the whole target reserved forces taking whenever any group is eligible.
                for reserved in [0, capacity(&store).unwrap().target()] {
                    let optimistic = retention::select(
                        &entries,
                        &lines,
                        capacity(&store).unwrap(),
                        retention::FlowKnowledge::Unconsulted,
                        now,
                        &incoming,
                        reserved,
                    )
                    .unwrap();
                    for refs in [BTreeSet::new(), BTreeSet::from([external]), all.clone()] {
                        let real = retention::select(
                            &entries,
                            &lines,
                            capacity(&store).unwrap(),
                            retention::FlowKnowledge::Known(&refs),
                            now,
                            &incoming,
                            reserved,
                        )
                        .unwrap();
                        if optimistic.selected.is_empty() {
                            assert!(real.selected.is_empty(), "entries={entries:?}, refs={refs:?}, incoming={incoming:?}, reserved={reserved}");
                        } else if real.selected.is_empty() {
                            only_unconsulted_selects = true;
                        } else {
                            both_select = true;
                        }
                    }
                }
            }
        }
        assert!(both_select, "some cases must reclaim in both modes");
        assert!(
            only_unconsulted_selects,
            "some cases must gain protection from flow knowledge"
        );
    }

    #[test]
    fn feedback_read_verifies_the_generation_once() {
        let (_root, store) = setup();
        let id = store.append(record("read"), false).unwrap();
        GENERATION_DECODES.with(|count| count.set(0));
        let entries = store.read().unwrap();
        assert_eq!(GENERATION_DECODES.with(|count| count.get()), 1);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].cid, id);
    }

    #[test]
    fn feedback_append_at_trigger_without_reclaim_verifies_the_generation_once() {
        let (_root, store) = setup();
        let mut expected = Vec::new();
        for i in 0..5 {
            expected.push(
                store
                    .append(sized_record(&store, &format!("held-{i}"), 9000, true), true)
                    .unwrap(),
            );
        }
        assert_eq!(checkpoint(&store).unwrap().bytes, 45000);
        let incoming = sized_record(&store, "at-trigger", 2000, true);
        GENERATION_DECODES.with(|count| count.set(0));
        expected.push(store.append(incoming, true).unwrap());
        assert_eq!(GENERATION_DECODES.with(|count| count.get()), 1);
        let state = checkpoint(&store).unwrap();
        assert_eq!(state.bytes, 47000);
        assert!(state.receipts.is_empty());
        let actual: Vec<_> = store.read().unwrap().iter().map(|e| e.cid).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn feedback_retention_refusal_with_nothing_reclaimed_verifies_once() {
        let (_root, store) = setup();
        for i in 0..5 {
            store
                .append(sized_record(&store, &format!("held-{i}"), 9000, true), true)
                .unwrap();
        }
        let before = store.read().unwrap();
        let rejected = checkpoint(&store).unwrap().rejected_capture;
        let incoming = sized_record(&store, "refused", 9000, true);
        GENERATION_DECODES.with(|count| count.set(0));
        let error = store.append(incoming, true).unwrap_err();
        assert!(error.to_string().contains("feedback store retention limit"));
        assert_eq!(
            GENERATION_DECODES.with(|count| count.get()),
            1,
            "refused with nothing reclaimed"
        );
        let state = checkpoint(&store).unwrap();
        assert_eq!(state.rejected_capture, rejected + 1);
        assert_eq!(state.bytes, 45000);
        assert!(state.receipts.is_empty());
        assert_eq!(store.read().unwrap(), before);
    }

    #[test]
    fn feedback_retention_refusal_after_reclaim_keeps_full_verification() {
        let (_root, store) = setup();
        let eligible = store
            .append(sized_record(&store, "eligible", 2000, false), false)
            .unwrap();
        let mut survivors = Vec::new();
        for i in 0..5 {
            survivors.push(
                store
                    .append(sized_record(&store, &format!("held-{i}"), 9000, true), true)
                    .unwrap(),
            );
        }
        let before = checkpoint(&store).unwrap();
        assert_eq!(before.bytes, 47000);
        assert!(before.receipts.is_empty());
        let incoming = sized_record(&store, "refused", 9000, true);
        GENERATION_DECODES.with(|count| count.set(0));
        let error = store.append(incoming, true).unwrap_err();
        assert!(error.to_string().contains("feedback store retention limit"));
        // Initial active decode, then commit's full read-back of survivors and old (3).
        assert_eq!(
            GENERATION_DECODES.with(|count| count.get()),
            3,
            "refused after reclaim did not make room"
        );
        let state = checkpoint(&store).unwrap();
        assert_eq!(state.rejected_capture, before.rejected_capture + 1);
        assert_eq!(state.bytes, 45000);
        assert_eq!(state.receipts.len(), 1);
        assert_eq!(state.receipts[0]["removedRecords"], json!(1));
        let actual: Vec<_> = store.read().unwrap().iter().map(|e| e.cid).collect();
        assert!(!actual.contains(&eligible));
        assert_eq!(actual, survivors);
    }

    #[test]
    fn feedback_oversized_record_refusal_reuses_verified_text() {
        let (_root, store) = setup();
        store.append(record("held"), false).unwrap();
        let before = store.read().unwrap();
        let rejected = checkpoint(&store).unwrap().rejected_capture;
        let incoming = sized_record(&store, "oversized", 10001, false);
        GENERATION_DECODES.with(|count| count.set(0));
        let error = store.append(incoming, false).unwrap_err();
        assert!(error
            .to_string()
            .contains("feedback record retention limit"));
        assert_eq!(GENERATION_DECODES.with(|count| count.get()), 1);
        assert_eq!(checkpoint(&store).unwrap().rejected_capture, rejected + 1);
        assert_eq!(store.read().unwrap(), before);
    }

    #[test]
    fn feedback_pending_transactions_keep_full_verification_before_the_next_append() {
        for (stage, expected_decodes) in [("generation", 2), ("activate", 3)] {
            let (_root, store) = setup();
            let protected = store
                .append_protected(record("protected"), true, true)
                .unwrap();
            FAIL_AT.with(|s| *s.borrow_mut() = Some(stage.into()));
            let result = store.append(record("interrupted"), false);
            FAIL_AT.with(|s| *s.borrow_mut() = None);
            assert!(result.is_err(), "fault {stage} reached");
            GENERATION_DECODES.with(|count| count.set(0));
            let after = store.append(record("after-restart"), false).unwrap();
            // Before activation: recovery checks old, then append checks old again (2).
            // After activation: recovery decodes next, finish decodes old (next it reads
            // back by length and digest), then append decodes next (3). Commit adds none.
            assert_eq!(
                GENERATION_DECODES.with(|count| count.get()),
                expected_decodes,
                "full recovery verification at {stage}"
            );
            let entries = store.read().unwrap();
            assert_eq!(entries[0].cid, protected);
            assert_eq!(entries.last().unwrap().cid, after);
            let expected = if stage == "activate" {
                vec![
                    record("protected"),
                    record("interrupted"),
                    record("after-restart"),
                ]
            } else {
                vec![record("protected"), record("after-restart")]
            };
            let actual: Vec<_> = entries.into_iter().map(|entry| entry.record).collect();
            assert_eq!(
                actual, expected,
                "activation determines survivors at {stage}"
            );
            assert!(!dir(&store).join("transaction.json").exists());
        }
    }

    #[test]
    fn feedback_capacity_append_refuses_a_link_to_an_unretained_occurrence_and_stays_readable() {
        let (_root, store) = setup();
        let kept = store.append(record("kept"), false).unwrap();
        let absent = Entry::captured(store.policy.clone(), record("absent"), true, false)
            .unwrap()
            .cid;
        let refusal = store
            .append(
                Feedback::CommitmentLink {
                    occurrence: absent,
                    commitment: kept,
                },
                true,
            )
            .unwrap_err();
        assert!(
            refusal
                .to_string()
                .contains("occurrence reference is not retained"),
            "{refusal}"
        );
        let held: Vec<_> = store.read().unwrap().iter().map(|e| e.cid).collect();
        assert_eq!(held, vec![kept]);
    }

    #[test]
    fn feedback_append_checks_the_line_it_is_about_to_write_and_not_only_the_entry_it_was_given() {
        // `append` is handed an entry and its serialized line. Both come from one constructor
        // today, so through the store's own calls they cannot disagree. Each case below hands
        // it a line that is not the entry's, as a fault in serialization would, and each is
        // refused by one of the two checks made on the line parsed back: without the check the
        // line would be committed and every later decode of the generation would fail.
        let (_root, store) = setup();
        let kept = store.append(record("kept"), false).unwrap();
        let honest = Entry::captured(store.policy.clone(), record("honest"), true, false).unwrap();

        // A line whose address is not the address of its content: `written.verify()`.
        let mut forged =
            Entry::captured(store.policy.clone(), record("forged"), true, false).unwrap();
        forged.cid = honest.cid;
        let line = serde_json::to_string(&forged).unwrap();
        {
            let _guard = store.coordinate(true).unwrap();
            let refusal = append(&store, honest.clone(), line).unwrap_err();
            assert!(
                matches!(refusal, FabricError::Integrity { .. }),
                "{refusal}"
            );
        }

        // A line that verifies and links to a record the store does not hold:
        // `validate_links(&entries, &written.record)`.
        let link = Entry::captured(
            store.policy.clone(),
            Feedback::CommitmentLink {
                occurrence: honest.cid,
                commitment: kept,
            },
            false,
            false,
        )
        .unwrap();
        let line = serde_json::to_string(&link).unwrap();
        {
            let _guard = store.coordinate(true).unwrap();
            let refusal = append(&store, honest, line).unwrap_err();
            assert!(
                refusal
                    .to_string()
                    .contains("occurrence reference is not retained"),
                "{refusal}"
            );
        }

        let held: Vec<_> = store.read().unwrap().iter().map(|e| e.cid).collect();
        assert_eq!(held, vec![kept]);
    }

    #[test]
    fn feedback_recovery_of_an_activated_transaction_decodes_the_new_generation_once() {
        // "activate" and "directory" stop after the new generation is active and before
        // finish runs: recovery decodes it, finish decodes the old one and removes it, the
        // append decodes the active one (3). "retire" stops after finish removed the old
        // slot and before the journal goes: recovery decodes the new generation, there is no
        // old one left to decode, the append decodes the active one (2).
        for (stage, expected_decodes) in [("activate", 3), ("directory", 3), ("retire", 2)] {
            let (_root, store) = setup();
            let first = store.append(record("first"), false).unwrap();
            FAIL_AT.with(|s| *s.borrow_mut() = Some(stage.into()));
            let result = store.append(record("interrupted"), false);
            FAIL_AT.with(|s| *s.borrow_mut() = None);
            assert!(result.is_err(), "fault {stage} reached");
            assert!(dir(&store).join("transaction.json").exists(), "{stage}");
            GENERATION_DECODES.with(|count| count.set(0));
            let after = store.append(record("after-restart"), false).unwrap();
            assert_eq!(
                GENERATION_DECODES.with(|count| count.get()),
                expected_decodes,
                "recovery of an activated transaction at {stage}"
            );
            let entries = store.read().unwrap();
            let records: Vec<_> = entries.iter().map(|entry| entry.record.clone()).collect();
            assert_eq!(
                records,
                vec![
                    record("first"),
                    record("interrupted"),
                    record("after-restart")
                ],
                "an activated append survives at {stage}"
            );
            assert_eq!(entries[0].cid, first);
            assert_eq!(entries[2].cid, after);
            assert!(!dir(&store).join("transaction.json").exists(), "{stage}");
            let slots = (0..2u8)
                .filter(|active| slot(&dir(&store), *active).exists())
                .count();
            assert_eq!(slots, 1, "one generation remains at {stage}");
        }
    }

    #[test]
    fn feedback_finish_refuses_a_slot_whose_bytes_changed_since_they_were_verified() {
        // On an append's commit, `finish` does not decode the two generations again: it reads
        // each slot back and compares its length and digest with the journal's. That
        // read-back is the only check that what is on disk is what was verified, so each of
        // its two calls is driven here. An append is stopped after activation and before
        // `finish`; one byte of one slot is changed, as a fault of the disk would; and
        // `finish` is run as that append's commit would have run it.
        for changed_new in [true, false] {
            let (_root, store) = setup();
            let acknowledged = vec![
                store.append(record("first"), false).unwrap(),
                store.append(record("second"), false).unwrap(),
            ];
            FAIL_AT.with(|s| *s.borrow_mut() = Some("directory".into()));
            let interrupted = store.append(record("interrupted"), false);
            FAIL_AT.with(|s| *s.borrow_mut() = None);
            assert!(interrupted.is_err(), "the append stopped before finish");
            let d = dir(&store);
            let txn: Transaction = parse(&fs::read(d.join("transaction.json")).unwrap()).unwrap();
            let old = txn.old.clone().unwrap();
            let (new_slot, old_slot) = (slot(&d, txn.next.active), slot(&d, old.active));
            let target = if changed_new { &new_slot } else { &old_slot };
            let mut bytes = fs::read(target).unwrap();
            let at = bytes.len() / 2;
            bytes[at] ^= 1;
            fs::write(target, &bytes).unwrap();

            let refusal = {
                let _guard = store.coordinate(true).unwrap();
                finish(&store, &txn, Verification::PreviouslyVerified).unwrap_err()
            };
            assert!(
                refusal
                    .to_string()
                    .contains("feedback generation integrity mismatch"),
                "changed_new={changed_new}: {refusal}"
            );
            assert!(old_slot.exists(), "the old generation is not removed");
            assert!(d.join("transaction.json").exists(), "the journal stays");

            // Nothing later removes anything either: the next append refuses in recovery.
            let again = store.append(record("after"), false).unwrap_err();
            assert!(
                again
                    .to_string()
                    .contains("feedback generation integrity mismatch"),
                "changed_new={changed_new}: {again}"
            );
            assert!(old_slot.exists() && new_slot.exists());
            assert!(d.join("transaction.json").exists());

            if changed_new {
                // The active generation is the damaged one, so a read refuses; what was
                // acknowledged is still on disk, whole, in the old slot.
                assert!(store.read().is_err());
                let text = String::from_utf8(fs::read(&old_slot).unwrap()).unwrap();
                let held: Vec<_> = decode(&text).unwrap().iter().map(|e| e.cid).collect();
                assert_eq!(held, acknowledged);
            } else {
                // The active generation is sound: a read returns what was acknowledged and
                // the record of the append that was activated before it stopped.
                let held: Vec<_> = store.read().unwrap().iter().map(|e| e.cid).collect();
                assert_eq!(held.len(), 3);
                assert_eq!(held[..2], acknowledged[..]);
            }
        }
    }

    #[test]
    fn feedback_crash_and_disk_full_at_every_transition_preserve_acknowledged_survivors() {
        for stage in [
            "journal",
            "generation",
            "checkpoint",
            "activate",
            "directory",
            "retire",
            "partial:transaction.next",
            "partial:generation-0.jsonl",
            "partial:state.next",
        ] {
            let (_root, store) = setup();
            let protected = store
                .append_protected(record("protected"), true, true)
                .unwrap();
            let before = store.read().unwrap();
            FAIL_AT.with(|s| *s.borrow_mut() = Some(stage.into()));
            let result = store.append(record("interrupted"), false);
            FAIL_AT.with(|s| *s.borrow_mut() = None);
            assert!(result.is_err(), "fault {stage} reached");
            assert!(
                accounting(&store).unwrap().0 <= 180000,
                "transaction reserve {stage}"
            );
            store.reclaim(false).unwrap();
            let entries = store.read().unwrap();
            assert!(
                entries.iter().any(|e| e.cid == protected),
                "acknowledged survivor {stage}"
            );
            assert_eq!(&entries[0], &before[0]);
            store.append(record("after-restart"), false).unwrap();
            assert!(!dir(&store).join("transaction.json").exists());
            assert!(!dir(&store).join("transaction.next").exists());
        }
    }
    #[test]
    fn feedback_compaction_faults_keep_protected_records_and_recover_receipts() {
        for stage in [
            "journal",
            "generation",
            "checkpoint",
            "activate",
            "directory",
            "retire",
        ] {
            let (_root, store) = setup();
            let id = store
                .append_protected(record("protected"), true, true)
                .unwrap();
            for i in 0..100 {
                if store.capacity().unwrap().retained_bytes >= 42500 {
                    break;
                }
                store.append(record(&format!("old-{i}")), false).unwrap();
            }
            assert!(store.capacity().unwrap().selected_bytes > 0);
            FAIL_AT.with(|s| *s.borrow_mut() = Some(stage.into()));
            assert!(store.reclaim(false).is_err());
            FAIL_AT.with(|s| *s.borrow_mut() = None);
            assert!(accounting(&store).unwrap().0 <= 180000);
            let after = store.reclaim(false).unwrap();
            assert!(after.retained_bytes <= 35000);
            assert!(store.read().unwrap().iter().any(|e| e.cid == id));
            assert!(after.recent_receipts.len() <= 2);
        }
    }

    // tests/fixtures/feedback-interrupted/form-NNNN/ holds one directory per fault stage
    // (starting with form-0001) and expected.json: ordered recovered addresses and
    // interrupted-record membership. This is separate from the quiescent feedback-forms tree.
    // Copy every regular store file, including journals and *.next, excluding locks only.
    // All six stages leave transaction.json. journal leaves the old slot and state;
    // generation adds the new slot; checkpoint also leaves state.next (the only *.next).
    // activate and directory have both slots and the new state; retire has only the new
    // slot and state. No named stage is omitted: even retire leaves the journal pending.
    const INTERRUPTED_STAGES: [&str; 6] = [
        "journal",
        "generation",
        "checkpoint",
        "activate",
        "directory",
        "retire",
    ];
    const INTERRUPTED_CHANGE: &str = "The form an interrupted append leaves has changed; do not edit a fixture; write the next one beside the old with WRITE_FEEDBACK_INTERRUPTED_FIXTURE, and keep every_committed_interrupted_form_is_still_recovered passing for every older form.";
    type InterruptedFiles = std::collections::BTreeMap<String, Vec<u8>>;

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct InterruptedExpected {
        addresses: Vec<String>,
        interrupted_present: bool,
    }

    fn interrupted_fixture_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/feedback-interrupted")
    }

    fn interrupted_directories(parent: &Path) -> Vec<PathBuf> {
        let mut directories: Vec<_> = fs::read_dir(parent)
            .unwrap_or_else(|error| panic!("cannot read {parent:?}: {error}; {INTERRUPTED_CHANGE}"))
            .map(|item| item.unwrap())
            .filter(|item| item.file_type().unwrap().is_dir())
            .map(|item| item.path())
            .collect();
        directories.sort();
        directories
    }

    fn interrupted_forms() -> Vec<PathBuf> {
        let forms: Vec<_> = interrupted_directories(&interrupted_fixture_root())
            .into_iter()
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("form-")
            })
            .collect();
        assert!(
            !forms.is_empty(),
            "no interrupted forms; {INTERRUPTED_CHANGE}"
        );
        forms
    }

    fn interrupted_files(directory: &Path) -> InterruptedFiles {
        let mut snapshot = InterruptedFiles::new();
        for item in fs::read_dir(directory).unwrap() {
            let item = item.unwrap();
            assert!(
                item.file_type().unwrap().is_file(),
                "non-file: {:?}",
                item.path()
            );
            let name = item.file_name().into_string().unwrap();
            if !name.ends_with(".lock") {
                snapshot.insert(name, fs::read(item.path()).unwrap());
            }
        }
        snapshot
    }

    fn write_interrupted_files(directory: &Path, snapshot: &InterruptedFiles) {
        fs::create_dir_all(directory).unwrap();
        for (name, bytes) in snapshot {
            assert_eq!(Path::new(name).components().count(), 1);
            fs::write(directory.join(name), bytes).unwrap();
        }
    }

    // setup() stays untouched. Repeat its literal policy here; test B compares the whole
    // interrupted stores from both constructors, including every embedded policy byte.
    // Opening an existing root validates policy only: it does not migrate or recover it.
    fn open_interrupted_store(root: &Path) -> FeedbackStore {
        let mut policy: Policy = serde_json::from_value(json!({
            "id": "fixture@2", "authority": "operator-test", "participant": null,
            "producers": ["brit"], "automaticCapture": true, "deliberateEvidence": true,
            "response": "report", "sharing": "separately-authorized"
        }))
        .unwrap();
        let parameters = json!({
            "totalBytes": 180000, "activeBytes": 50000, "replacementBytes": 50000,
            "controlBytes": 80000, "recordBytes": 10000, "triggerPercent": 85,
            "resetPercent": 70, "routineDays": 7, "resolvedDays": 30,
            "recentReceipts": 2, "dwellSeconds": 0
        });
        policy.capacity = Some(
            Capacity::resolve(
                "fixture@1".into(),
                json!({
                    "id": "fixture", "version": 1, "established_by": "operator-test",
                    "binding": "binding-local", "permits": ["reclaim-eligible-feedback"],
                    "parameter-bounds": {"routineDays": {"min": 7}, "resolvedDays": {"min": 30},
                        "controlBytes": {"min": 65536}, "recentReceipts": {"min": 1, "max": 32}},
                    "why": "test", "scope": {"path": ".eprfs/status/feedback"},
                    "measure": parameters, "permitted-local-parameters": []
                }),
                json!({}),
            )
            .unwrap(),
        );
        FeedbackStore::new(root, policy).unwrap()
    }

    fn build_interrupted_store(
        store: &FeedbackStore,
        stage: &str,
    ) -> (InterruptedFiles, InterruptedExpected) {
        let mut addresses = vec![
            store
                .append(record("form-first"), false)
                .unwrap()
                .to_string(),
            store
                .append_protected(record("form-protected"), true, true)
                .unwrap()
                .to_string(),
            store
                .append(record("form-third"), false)
                .unwrap()
                .to_string(),
        ];
        let incoming = record("form-interrupted");
        let incoming_id = Entry::captured(store.policy.clone(), incoming.clone(), true, false)
            .unwrap()
            .cid
            .to_string();
        FAIL_AT.with(|fault_stage| *fault_stage.borrow_mut() = Some(stage.to_owned()));
        let attempted = store.append(incoming, false);
        FAIL_AT.with(|fault_stage| *fault_stage.borrow_mut() = None);
        assert!(
            attempted.is_err(),
            "interrupted fixture fault {stage} was not reached"
        );
        // Snapshot before any recovery. No clock-bearing receipt or signal may enter a form.
        let snapshot = interrupted_files(&dir(store));
        assert!(
            snapshot.contains_key("transaction.json"),
            "missing journal at {stage}"
        );
        assert!(
            !snapshot.contains_key("signal.json"),
            "clock-bearing signal at {stage}"
        );
        let transaction: Transaction =
            serde_json::from_slice(&snapshot["transaction.json"]).unwrap();
        let saved_state: Checkpoint = serde_json::from_slice(&snapshot["state.json"]).unwrap();
        for state in [
            &saved_state,
            transaction.old.as_ref().unwrap(),
            &transaction.next,
        ] {
            assert!(
                state.receipts.is_empty(),
                "clock-bearing receipts at {stage}"
            );
            assert_eq!(state.rejected_capture, 0, "unexpected refusal at {stage}");
            assert!(
                state.bytes < 10000,
                "fixture must stay below pressure thresholds"
            );
        }
        assert_eq!(transaction.legacy_digest, None);
        assert_eq!(transaction.old.as_ref().unwrap().active, 1);
        assert_eq!(transaction.next.active, 0);
        let interrupted_present = matches!(stage, "activate" | "directory" | "retire");
        if interrupted_present {
            addresses.push(incoming_id);
        }
        (
            snapshot,
            InterruptedExpected {
                addresses,
                interrupted_present,
            },
        )
    }

    // These fixtures hold the on-disk form left by an interrupted append.
    // The same recorder writes and recovers them, preserving acknowledged records.
    // Nothing here speaks of a generation the recovering recorder cannot decode.
    // That question awaits the steward in recovery-retires-unread-generation in
    // genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc11/undecided.json.

    #[test]
    fn every_committed_interrupted_form_is_still_recovered() {
        for form in interrupted_forms() {
            let expected: std::collections::BTreeMap<String, InterruptedExpected> =
                serde_json::from_slice(&fs::read(form.join("expected.json")).unwrap()).unwrap();
            let stages = interrupted_directories(&form);
            let stage_names: Vec<_> = stages
                .iter()
                .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
                .collect();
            assert!(!stage_names.is_empty(), "no interrupted stages in {form:?}");
            assert_eq!(
                stage_names,
                expected.keys().cloned().collect::<Vec<_>>(),
                "every stage needs expectations: {form:?}"
            );
            for stage_path in stages {
                let stage = stage_path.file_name().unwrap().to_str().unwrap();
                let outcome = &expected[stage];
                let restored_root = tempfile::tempdir().unwrap();
                let status_path = restored_root.path().join(".eprfs/status");
                fs::create_dir_all(&status_path).unwrap();
                fs::write(status_path.join("flows.jsonl"), b"").unwrap();
                fs::write(status_path.join("feedback.lock"), b"").unwrap();
                let restored = open_interrupted_store(restored_root.path());
                let frozen = interrupted_files(&stage_path);
                assert!(
                    frozen.contains_key("transaction.json"),
                    "no pending transaction: {stage_path:?}"
                );
                write_interrupted_files(&dir(&restored), &frozen);

                // A read does not recover. It answers from the checkpoint as the fault left
                // it, which already names the interrupted record from activation on, and it
                // leaves the journal where it is.
                let before_recovery: Vec<_> = restored
                    .read()
                    .unwrap()
                    .iter()
                    .map(|entry| entry.cid.to_string())
                    .collect();
                assert_eq!(
                    before_recovery, outcome.addresses,
                    "read before recovery at {stage_path:?}"
                );
                assert!(
                    dir(&restored).join("transaction.json").exists(),
                    "a read removed the journal at {stage_path:?}"
                );

                // read() takes a shared lock and does NOT recover. An exact retry of an
                // acknowledged append enters generation::append -> recover_active under
                // the exclusive coordination lock, then deduplicates without a new commit.
                // The following read observes that command's completed recovery.
                let retry_id = restored.append(record("form-first"), false).unwrap();
                assert_eq!(
                    outcome.addresses.first(),
                    Some(&retry_id.to_string()),
                    "retry changed the first acknowledged address: {stage_path:?}"
                );
                let recovered = restored.read().unwrap();
                let recovered_addresses: Vec<_> = recovered
                    .iter()
                    .map(|entry| entry.cid.to_string())
                    .collect();
                assert_eq!(
                    recovered_addresses, outcome.addresses,
                    "recovery at {stage_path:?}"
                );
                assert_eq!(
                    recovered
                        .iter()
                        .any(|entry| entry.record == record("form-interrupted")),
                    outcome.interrupted_present,
                    "interrupted membership at {stage_path:?}"
                );
                let recovered_files = interrupted_files(&dir(&restored));
                assert!(
                    !recovered_files.contains_key("transaction.json"),
                    "journal remains at {stage_path:?}"
                );
                assert!(
                    recovered_files.keys().all(|name| !name.ends_with(".next")),
                    "temporary state remains at {stage_path:?}"
                );

                let probe = record("interrupted-compatibility-probe-only");
                assert!(
                    recovered.iter().all(|entry| entry.record != probe),
                    "probe already present at {stage_path:?}"
                );
                let probe_id = restored.append(probe, false).unwrap();
                let mut after_addresses = outcome.addresses.clone();
                after_addresses.push(probe_id.to_string());
                let after_entries = restored.read().unwrap();
                let actual_addresses: Vec<_> = after_entries
                    .iter()
                    .map(|entry| entry.cid.to_string())
                    .collect();
                assert_eq!(
                    actual_addresses, after_addresses,
                    "append after recovery at {stage_path:?}"
                );
            }
        }
    }

    #[test]
    fn the_newest_interrupted_form_is_what_this_recorder_leaves() {
        let mut snapshots = std::collections::BTreeMap::new();
        let mut expected = std::collections::BTreeMap::new();
        for stage in INTERRUPTED_STAGES {
            let (_fixture_root, fixture_store) = setup();
            let (snapshot, outcome) = build_interrupted_store(&fixture_store, stage);
            let repeated_root = tempfile::tempdir().unwrap();
            let repeated_store = open_interrupted_store(repeated_root.path());
            repeated_store.migrate(true).unwrap();
            let (repeated, repeated_outcome) = build_interrupted_store(&repeated_store, stage);
            assert_eq!(
                snapshot, repeated,
                "setup and opening helper differ at {stage}"
            );
            assert_eq!(
                outcome, repeated_outcome,
                "opening helper changed addresses at {stage}"
            );
            snapshots.insert(stage, snapshot);
            expected.insert(stage, outcome);
        }
        let mut expected_bytes = serde_json::to_vec_pretty(&expected).unwrap();
        expected_bytes.push(b'\n');
        if let Some(name) = std::env::var_os("WRITE_FEEDBACK_INTERRUPTED_FIXTURE") {
            let name = name
                .into_string()
                .expect("fixture name must be UTF-8 form-NNNN");
            let digits = name
                .strip_prefix("form-")
                .expect("fixture name must be form-NNNN");
            assert!(
                digits.len() == 4 && digits.bytes().all(|byte| byte.is_ascii_digit()),
                "fixture name must be form-NNNN"
            );
            let parent = interrupted_fixture_root();
            fs::create_dir_all(&parent).unwrap();
            let destination = parent.join(name);
            fs::create_dir(&destination).unwrap_or_else(|error| {
                panic!(
                    "refusing to overwrite or create interrupted fixture {destination:?}: {error}"
                )
            });
            for (stage, snapshot) in &snapshots {
                write_interrupted_files(&destination.join(stage), snapshot);
            }
            fs::write(destination.join("expected.json"), &expected_bytes).unwrap();
            panic!("Interrupted fixture written to {destination:?}; run the test again without WRITE_FEEDBACK_INTERRUPTED_FIXTURE. {INTERRUPTED_CHANGE}");
        }
        let newest = interrupted_forms().pop().unwrap();
        assert_eq!(
            fs::read(newest.join("expected.json")).unwrap(),
            expected_bytes,
            "{newest:?}: {INTERRUPTED_CHANGE}"
        );
        let stages: Vec<_> = interrupted_directories(&newest)
            .into_iter()
            .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            stages,
            snapshots.keys().copied().collect::<Vec<_>>(),
            "{newest:?}: {INTERRUPTED_CHANGE}"
        );
        for (stage, snapshot) in snapshots {
            let frozen = interrupted_files(&newest.join(stage));
            assert_eq!(
                snapshot.keys().collect::<Vec<_>>(),
                frozen.keys().collect::<Vec<_>>(),
                "file set at {newest:?}/{stage}: {INTERRUPTED_CHANGE}"
            );
            for (name, bytes) in snapshot {
                assert_eq!(
                    bytes, frozen[&name],
                    "bytes at {newest:?}/{stage}/{name}: {INTERRUPTED_CHANGE}"
                );
            }
        }
    }
}
