//! Accept an existing verified witness on retry; published notes are never rolled back, and a
//! build note of a newer epoch than this writer writes is never written over.
use super::*;

/// The brit build-note epoch this writer writes: set on every `build put` child as
/// `BRIT_BUILD_EPOCH`, never taken from the inherited environment (the repository decides, not a
/// shell). Held in step with `writer` in `genesis/orchestrator/scripts/build-note-epochs.json`
/// (the drift test in this module reads that file). A brit older than 0.3.16 ignores the variable.
pub(super) const WRITER_BUILD_EPOCH: u64 = 3;

/// What stands on the step and commit this run would attest.
#[derive(Debug, PartialEq, Eq)]
enum Standing {
    /// No note, or one of this writer's epoch or older that differs (a put replaces it).
    Open,
    /// A readable note equal on step, inputs, agent, success, output and manifest.
    Same,
    /// A newer note this run cannot confirm attests the same output; it may not be replaced.
    Newer(Newer),
}

#[derive(Debug, PartialEq, Eq)]
enum Newer {
    Epoch(u64),
    /// brit refused to replace and did not say which epoch.
    EpochUnknown,
    Scheme(u64),
}

impl Newer {
    /// The refusal a person can act on: no record was made (a refusal at the put may leave orphan blobs, which the caller names). It exits with `EXIT_GAP`, epr's own
    /// refusal code, not brit's exit 3.
    fn refusal(&self, step: &str, commit: &str) -> ArtifactError {
        let note_ref = format!("refs/notes/brit/build/{}", step.replace(':', "%3A"));
        let message = match self {
            Self::Scheme(n) => format!(
                "artifact put refused: {note_ref} on {commit} holds a note under signature scheme \
                 {n} this reader cannot check; no record was made."
            ),
            Self::Epoch(n) => format!(
                "artifact put refused: {note_ref} on {commit} holds a brit.build@{n} note this run \
                 cannot confirm attests the same output; no record was made. Re-run when this \
                 device writes brit.build@{n} (or newer)."
            ),
            Self::EpochUnknown => format!(
                "artifact put refused: {note_ref} on {commit} holds a newer brit.build note this \
                 run cannot confirm attests the same output; no record was made. Re-run when \
                 this device writes a newer brit.build epoch."
            ),
        };
        ArtifactError::Gap(message)
    }
}

/// `held: <commit> note epoch N is not implemented by this reader` and
/// `held: <commit> signature scheme N is not implemented by this reader`, as brit prints them on
/// stderr: the only two reasons its `held:` carries. An epoch not above the writer's is today's
/// behaviour; a signature scheme is never ours to replace.
fn held_newer(stderr: &str) -> Option<Newer> {
    // A brit.build@3 note copied onto this commit is never returned as a row; brit prints
    // `misplaced-attestation:` and a put at epoch 2 would refuse to replace it. Under a writer at
    // epoch 3 it is only a miss, and the put proceeds.
    if WRITER_BUILD_EPOCH < 3
        && stderr
            .lines()
            .any(|line| line.starts_with("misplaced-attestation: "))
    {
        return Some(Newer::Epoch(3));
    }
    for line in stderr.lines() {
        let Some(rest) = line.strip_prefix("held: ") else {
            continue;
        };
        let reason = rest.split_once(' ').map_or("", |(_, reason)| reason);
        let number = |prefix: &str| -> Option<u64> {
            reason
                .strip_prefix(prefix)?
                .strip_suffix(" is not implemented by this reader")?
                .parse()
                .ok()
        };
        if let Some(n) = number("note epoch ") {
            if n > WRITER_BUILD_EPOCH {
                return Some(Newer::Epoch(n));
            }
        } else if let Some(n) = number("signature scheme ") {
            return Some(Newer::Scheme(n));
        }
    }
    None
}

/// brit's own refusal: exit 3, or "refusing to replace a brit.build@<existing> note".
fn put_refused_as_newer(code: Option<i32>, stderr: &str) -> Option<Newer> {
    if code != Some(3) && !stderr.contains("refusing to replace") {
        return None;
    }
    let existing = stderr
        .split("refusing to replace a brit.build@")
        .nth(1)
        .and_then(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        });
    Some(existing.map_or(Newer::EpochUnknown, Newer::Epoch))
}

fn inspect(
    repo: &Path,
    key: &ClosureKey,
    step: &str,
    output: &BlobCid,
    agent: &str,
) -> ArtifactResult<Standing> {
    // Brit verifies the signature and the step binding before returning this typed body.
    // A missing/unverifiable note returns no JSON; it cannot satisfy an idempotent retry.
    inspect_commit(repo, key, step, output, agent, &key.head)
}
pub(super) fn matches(
    repo: &Path,
    key: &ClosureKey,
    output: &BlobCid,
    agent: &str,
    commit: &str,
) -> ArtifactResult<bool> {
    Ok(inspect_commit(
        repo,
        key,
        "mesh-build:elohim-storage",
        output,
        agent,
        commit,
    )? == Standing::Same)
}
fn inspect_commit(
    repo: &Path,
    key: &ClosureKey,
    step: &str,
    output: &BlobCid,
    agent: &str,
    commit: &str,
) -> ArtifactResult<Standing> {
    let args = ["build", "get", "--step", step, "--commit", commit];
    let got = brit_raw(repo, &args, &[])?;
    if !got.status.success() {
        return Err(brit_failed(&args, &got));
    }
    let stdout = String::from_utf8_lossy(&got.stdout);
    let stderr = String::from_utf8_lossy(&got.stderr);
    let Ok(body) = serde_json::from_str::<serde_json::Value>(&stdout) else {
        return Ok(held_newer(&stderr).map_or(Standing::Open, Standing::Newer));
    };
    if crate::flow::walk::build_note_for_commit(&body, commit)
        && binds(&body, step, &key.key_cid, &key.method, output, agent)
    {
        return Ok(Standing::Same);
    }
    match body["epoch"].as_u64() {
        Some(epoch) if epoch > WRITER_BUILD_EPOCH => Ok(Standing::Newer(Newer::Epoch(epoch))),
        _ => Ok(Standing::Open),
    }
}

/// Refuse, before any payload-store, custody or flow write, when a newer note stands that this
/// run cannot confirm attests the same output.
pub(super) fn precheck(
    repo: &Path,
    key: &ClosureKey,
    step: &str,
    output: &BlobCid,
    agent: &str,
) -> ArtifactResult<()> {
    match inspect(repo, key, step, output, agent)? {
        Standing::Newer(newer) => Err(newer.refusal(step, &key.head)),
        Standing::Same | Standing::Open => Ok(()),
    }
}

pub(super) fn publish(
    repo: &Path,
    args: &[&str],
    key: &ClosureKey,
    step: &str,
    output: &BlobCid,
    agent: &str,
) -> ArtifactResult<()> {
    match inspect(repo, key, step, output, agent)? {
        Standing::Same => return Ok(()),
        Standing::Newer(newer) => return Err(newer.refusal(step, &key.head)),
        Standing::Open => {}
    }
    let epoch = WRITER_BUILD_EPOCH.to_string();
    let put = brit_raw(repo, args, &[("BRIT_BUILD_EPOCH", &epoch)])?;
    if put.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&put.stderr);
    if let Some(newer) = put_refused_as_newer(put.status.code(), &stderr) {
        return Err(newer.refusal(step, &key.head));
    }
    Err(brit_failed(args, &put))
}

fn binds(
    body: &serde_json::Value,
    step: &str,
    key_cid: &BlobCid,
    method: &BlobCid,
    output: &BlobCid,
    agent: &str,
) -> bool {
    let cid_matches = |field: &str, cid: &BlobCid| {
        body[field] == cid.to_string() || body[field] == serde_json::json!(cid.as_cid().to_bytes())
    };
    body["stepName"] == step
        && body["inputsHash"] == key_cid.to_string()
        && body["agentId"] == agent
        && body["success"] == true
        && cid_matches("outputCid", output)
        && cid_matches("manifestCid", method)
}

pub(super) fn storage_note(
    repo: &Path,
    row: &peer::SiblingArtifact,
    output: &BlobCid,
) -> ArtifactResult<(String, u64)> {
    let step = "mesh-build:elohim-storage";
    let body: serde_json::Value = serde_json::from_str(&brit(
        repo,
        &["build", "get", "--step", step, "--commit", &row.commit],
    )?)?;
    let key = inputs::recorded_key(row)?;
    let agent = row
        .agent_id
        .as_deref()
        .ok_or_else(|| unrecorded("missing agent"))?;
    if !crate::flow::walk::build_note_for_commit(&body, &row.commit)
        || !binds(
            &body,
            step,
            &key_cid(&key).map_err(unrecorded)?,
            &key.method,
            output,
            agent,
        )
    {
        return Err(unrecorded("unverified storage build"));
    }
    let note = body["cid"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| unrecorded("no build note CID"))?;
    Ok((
        note,
        body["buildDurationMs"]
            .as_u64()
            .ok_or_else(|| unrecorded("missing build duration"))?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_writer_epoch_equals_the_declared_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../genesis/orchestrator/scripts/build-note-epochs.json");
        let declared: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(declared["writer"].as_u64(), Some(WRITER_BUILD_EPOCH));
        for scope in ["gate", "ci"] {
            assert_eq!(
                declared["commitReadFloor"][scope],
                crate::flow::walk::COMMIT_EPOCH
            );
        }
        let epochs: Vec<u64> = declared["epochs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_u64().unwrap())
            .collect();
        assert!(
            epochs.contains(&WRITER_BUILD_EPOCH),
            "the writer epoch is one the readers accept"
        );
    }

    #[test]
    fn held_epoch_above_the_writer_or_any_scheme_is_newer_and_the_rest_is_not() {
        let held = |reason: &str| held_newer(&format!("held: {} {reason}", "a".repeat(40)));
        assert_eq!(
            held("note epoch 4 is not implemented by this reader"),
            Some(Newer::Epoch(4))
        );
        assert_eq!(held("note epoch 2 is not implemented by this reader"), None);
        assert_eq!(held("note epoch 0 is not implemented by this reader"), None);
        assert_eq!(
            held("signature scheme 9 is not implemented by this reader"),
            Some(Newer::Scheme(9))
        );
        assert_eq!(held("something else entirely"), None);
        assert_eq!(held_newer("unverifiable: abc bad"), None);
        assert_eq!(
            held_newer("misplaced-attestation: aaaa signed commit bbbb"),
            None,
            "a fresh run can replace a misplaced @3 at the same epoch"
        );
    }

    #[test]
    fn brit_put_refusal_is_recognised_by_exit_three_or_its_text() {
        let text = "brit build put: refusing to replace a brit.build@3 note on abc with brit.build@2; the existing note is newer";
        assert_eq!(put_refused_as_newer(Some(3), text), Some(Newer::Epoch(3)));
        assert_eq!(put_refused_as_newer(Some(1), text), Some(Newer::Epoch(3)));
        assert_eq!(put_refused_as_newer(Some(3), ""), Some(Newer::EpochUnknown));
        assert_eq!(put_refused_as_newer(Some(1), "fatal: boom"), None);
        assert_eq!(put_refused_as_newer(None, ""), None);
    }

    #[test]
    fn the_refusal_names_the_ref_the_commit_and_what_to_do() {
        let ArtifactError::Gap(text) = Newer::Epoch(3).refusal("mesh-build:p", "c0ffee") else {
            panic!("a refusal is a Gap, which exits with EXIT_GAP");
        };
        assert_eq!(
            text,
            "artifact put refused: refs/notes/brit/build/mesh-build%3Ap on c0ffee holds a \
             brit.build@3 note this run cannot confirm attests the same output; no record was \
             made. Re-run when this device writes brit.build@3 (or newer)."
        );
        let ArtifactError::Gap(text) = Newer::Scheme(9).refusal("s", "c") else {
            panic!("a refusal is a Gap");
        };
        assert!(
            text.contains("signature scheme 9 this reader cannot check"),
            "{text}"
        );
    }
}
