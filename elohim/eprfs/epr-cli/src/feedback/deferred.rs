//! Recover Brit v1 observations left while another recorder was busy. Unlike
//! gap notes, these belong to a specific checkout and contain a command outcome.
//! No session was saved. Never attribute them to the person running this drain.
use super::{claim, spool, FeedbackStore, Result};
use elohim_epr_rea::feedback::{Feedback, Occurrence, Outcome, Source};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    v: u8,
    producer: String,
    operation: String,
    root: PathBuf,
    at: String,
    outcome: Outcome,
    elapsed_ms: u64,
    invocation: String,
    claim: String,
    emitter: String,
}

impl Pending {
    fn occurrence(self) -> Option<Occurrence> {
        if self.v != 1
            || self.producer != "brit"
            || !self.claim.starts_with("brit/")
            || !claim::valid_claim(&self.claim)
            || claim::valid_emitter(Some(&self.emitter)).is_none()
            || !self.emitter.starts_with("release:") && !self.emitter.starts_with("unrecorded:")
            || self.operation.is_empty()
            || self.operation.len() > 64
            || !self
                .operation
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'-')
            || self.invocation.is_empty()
            || self.invocation.len() > 128
            || !self
                .invocation
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || chrono::DateTime::parse_from_rfc3339(&self.at).is_err()
        {
            return None;
        }
        // Stable across replays without copying the raw correlation token or
        // borrowing the collector's current session, release or wall clock.
        let run = format!("deferred-{:x}", Sha256::digest(self.invocation.as_bytes()));
        let outcome = serde_json::to_value(self.outcome).ok()?;
        let item = format!("{} {} {}", self.claim, outcome.as_str()?, self.emitter);
        Some(Occurrence {
            source: Source {
                producer: self.producer,
                run,
                item,
            },
            observed_at: self.at,
            participant: None,
            subject: self.claim,
            outcome: self.outcome,
            count: 1,
            duration_ms: Some(self.elapsed_ms),
            impact: None,
            message: None,
            detail: json!({"emitter":self.emitter}),
        })
    }
}

type Item = (Occurrence, PathBuf, Vec<u8>, (u64, u64));

pub(crate) struct Scan {
    batch: Vec<Item>,
    pub(crate) skipped: usize,
    pub(crate) foreign: usize,
    pub(crate) bounded: bool,
}

impl Scan {
    pub(crate) fn pending(&self) -> usize {
        self.batch.len()
    }
}

pub(crate) fn scan(root: &Path, dir: &Path) -> Result<Scan> {
    let root = root.canonicalize()?;
    let (mut skipped, mut foreign) = (0, 0);
    let mut bounded = false;
    let mut batch = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    for (i, file) in entries.into_iter().flatten().enumerate() {
        if i == spool::WALK {
            bounded = true;
            break;
        }
        let path = file?.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            skipped += 1;
            continue;
        };
        if stem.len() != 32 || !stem.bytes().all(|c| c.is_ascii_hexdigit()) {
            skipped += 1;
            continue;
        }
        let Some((bytes, id)) = spool::read_bounded(&path) else {
            skipped += 1;
            continue;
        };
        let Ok(note) = serde_json::from_slice::<Pending>(&bytes) else {
            skipped += 1;
            continue;
        };
        if !note.root.is_absolute() || note.root.canonicalize().ok().as_ref() != Some(&root) {
            foreign += 1;
            continue;
        }
        let Some(o) = note.occurrence() else {
            skipped += 1;
            continue;
        };
        if batch.len() == spool::BATCH {
            bounded = true;
            break;
        }
        batch.push((o, path, bytes, id));
    }
    Ok(Scan {
        batch,
        skipped,
        foreign,
        bounded,
    })
}

pub(super) fn drain(store: &FeedbackStore, root: &Path, dry: bool) -> Result<Value> {
    let dir = spool::dir(&|k| std::env::var_os(k))
        .ok_or("no deferred directory")?
        .with_file_name("feedback-deferred");
    let mut known = BTreeMap::new();
    for entry in store.read()? {
        if let Feedback::Occurrence(o) = entry.record {
            if o.source.producer == "brit" {
                known.insert((o.source.run.clone(), o.source.item.clone()), o);
            }
        }
    }
    let Scan {
        mut batch,
        mut skipped,
        foreign,
        bounded,
    } = scan(root, &dir)?;
    let (mut drained, mut duplicate, mut eligible) = (0, 0, 0);
    batch.sort_by(|a, b| (&a.0.observed_at, &a.1).cmp(&(&b.0.observed_at, &b.1)));
    for (o, path, bytes, id) in batch {
        let key = (o.source.run.clone(), o.source.item.clone());
        if let Some(existing) = known.get(&key) {
            if existing != &o {
                skipped += 1;
                continue;
            }
            duplicate += 1;
        } else {
            eligible += 1;
            if !dry {
                store.append(Feedback::Occurrence(o.clone()), false)?;
            }
            known.insert(key, o);
        }
        if dry {
            continue;
        }
        if spool::read_bounded(&path) == Some((bytes, id)) && spool::remove_same_file(&path, id)? {
            drained += 1;
        } else {
            skipped += 1
        }
    }
    Ok(
        json!({"dryRun":dry,"eligible":eligible,"duplicate":duplicate,"drained":drained,
        "skipped":skipped,"foreign":foreign,"bounded":bounded}),
    )
}
