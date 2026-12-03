//! Replay the immutable v1 files published by Brit when another recorder is in flight.
//! Source identity and observation time come from the file, independent of the drainer.
use super::{claim, spool, Result};
use elohim_epr_rea::{
    feedback::{Feedback, Occurrence, Outcome, Policy, Source},
    feedback_store::FeedbackStore,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::ErrorKind,
    path::Path,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Deferred {
    v: u8,
    at: String,
    producer: String,
    operation: String,
    outcome: Outcome,
    invocation: String,
    elapsed_ms: u64,
    root: std::path::PathBuf,
    claim: String,
    emitter: String,
}

impl Deferred {
    fn occurrence(self, policy: &Policy) -> Option<Occurrence> {
        if self.v != 1
            || self.producer != "brit"
            || !claim::valid_claim(&self.claim)
            || !super::structured_operation(&self.operation)
            || !super::valid_invocation(&self.invocation)
            || chrono::DateTime::parse_from_rfc3339(&self.at).is_err()
        {
            return None;
        }
        let outcome = serde_json::to_value(&self.outcome).ok()?;
        let emitter = claim::valid_emitter(Some(&self.emitter));
        let item = match emitter {
            Some(e) => format!("{} {} {e}", self.claim, outcome.as_str()?),
            None => format!("{} {}", self.claim, outcome.as_str()?),
        };
        Some(Occurrence {
            source: Source {
                producer: self.producer,
                run: self.invocation,
                item,
            },
            observed_at: self.at,
            participant: policy.participant.clone(),
            subject: self.claim,
            outcome: self.outcome,
            count: 1,
            duration_ms: Some(self.elapsed_ms),
            impact: None,
            message: None,
            detail: emitter.map_or(Value::Null, |e| json!({"emitter":e})),
        })
    }
}

pub(super) fn drain(
    root: &Path,
    store: &FeedbackStore,
    policy: &Policy,
    started: Instant,
) -> Result<Value> {
    let Some(dir) = spool::dir(&|k| std::env::var_os(k)) else {
        return Ok(json!({"drained":0}));
    };
    let dir = dir.with_file_name("feedback-deferred");
    let entries = match dir.read_dir() {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(json!({"drained":0})),
        Err(e) => return Err(e.into()),
    };
    let root = root.canonicalize()?;
    let budget = Duration::from_millis(
        std::env::var("EPR_FEEDBACK_CEILING_MS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(30_000),
    );
    let mut drained = 0;
    let mut skipped = 0;
    for entry in entries.take(spool::WALK) {
        if started.elapsed() >= budget || drained >= spool::BATCH {
            break;
        }
        let path = entry?.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().is_none_or(|ext| ext != "json")
            || stem.len() != 32
            || !stem
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            continue;
        }
        let Some((bytes, identity)) = spool::read_bounded(&path) else {
            skipped += 1;
            continue;
        };
        let Ok(record) = serde_json::from_slice::<Deferred>(&bytes) else {
            skipped += 1;
            continue;
        };
        if record.root != root {
            continue;
        }
        let Some(occurrence) = record.occurrence(policy) else {
            skipped += 1;
            continue;
        };
        // append synchronizes and deduplicates under the store's existing writer lock.
        // A process dying here leaves the same source for the next process to replay.
        store.append(Feedback::Occurrence(occurrence), false)?;
        if spool::unlink_same(&path, identity)? {
            drained += 1;
        } else {
            skipped += 1;
        }
    }
    Ok(json!({"drained":drained,"skipped":skipped}))
}
