//! Record one native named-suite output as a Produce on the existing gate verdict channel.
//! Brit verifies both local notes. The signed result tree contains the exact result.json
//! bytes that cross with the record, so the consumer can check the output independently.
use crate::flow::ledger_view::LocalFlowStore;
use std::{
    io::{Read, Write},
    path::Path,
};

use base64::{engine::general_purpose::STANDARD, Engine};
use cid::Cid;
use elohim_epr_rea::{AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb};
use eprfs_core::{
    encode_tree, BlobCid, DerivationBasis, DerivationKey, DerivationRecord, EprRef, KeyInput,
    TreeEntry, TreeEntryKind, TreeLimits, TreeNode, Witness,
};
use serde::Deserialize;

use crate::flow::{repository_scope, FlowError, FlowResult};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    commit: String,
    closure: String,
    attestation_id: BlobCid,
    record: DerivationRecord,
    result_bytes: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Build {
    cid: BlobCid,
    step_name: String,
    #[serde(default)]
    output_cid: Vec<u8>,
    success: bool,
    inputs_hash: String,
    agent_id: String,
    built_at: String,
    build_duration_ms: u64,
}

const CORPUS: &str = "eprfs-live-corpus";
const TARGETS: [&str; 5] = [
    "flow_cites",
    "flow_scope",
    "live_manifest_integrity",
    "feedback_judge",
    "feedback_readings",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CorpusReceipt {
    project: String,
    commit: String,
    closure: String,
    attestation_id: BlobCid,
    verdict: serde_json::Value,
}

pub(crate) fn check_corpus(result: &serde_json::Value) -> Result<(), String> {
    if result["project"] != CORPUS
        || result["targets"].as_object().map(|m| m.len()) != Some(TARGETS.len())
        || TARGETS
            .iter()
            .any(|name| result["targets"][*name].as_u64().unwrap_or(0) == 0)
        || ["carry", "grant"].iter().any(|field| {
            result[*field]
                .as_str()
                .and_then(|v| v.parse::<Cid>().ok())
                .is_none()
        })
    {
        return Err("invalid live corpus targets or carry identifiers".into());
    }
    Ok(())
}

// A flat whole-tree projection. material.json is the exact canonical gate material:
// Brit's inputsHash already is its raw SHA-256 digest. The second leaf identifies
// the particular execution, so different grants and build notes cannot alias.
pub(crate) fn corpus_key(value: &serde_json::Value) -> Result<DerivationKey, String> {
    use eprfs_core::{
        project_view, MethodDescriptor, SpineWalk, TreePath, View, WalkStats, WalkedNode,
    };
    let digest = |field: &str| -> Result<BlobCid, String> {
        let hex = value[field].as_str().ok_or("missing digest")?;
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("invalid corpus {field}"));
        }
        let mut bytes = [0; 32];
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|e| e.to_string())?;
        }
        let hash = cid::multihash::Multihash::wrap(0x12, &bytes).map_err(|e| e.to_string())?;
        BlobCid::parse(&Cid::new_v1(0x55, hash).to_string()).map_err(|e| e.to_string())
    };
    let execution = serde_json::json!({
        "commit":value["commit"], "attestationId":value["attestationId"],
        "observedAt":value["observedAt"], "grant":value["grant"], "carry":value["carry"],
    });
    let leaf = |name: &[u8], blob: BlobCid| TreeEntry {
        name: name.to_vec(),
        kind: TreeEntryKind::File {
            blob: blob.into(),
            executable: false,
        },
    };
    let node = TreeNode::new(vec![
        leaf(
            b"execution.json",
            BlobCid::compute_raw(execution.to_string().as_bytes()),
        ),
        leaf(b"material.json", digest("closure")?),
    ])
    .map_err(|e| e.to_string())?;
    let limits = TreeLimits::default();
    let (root, _) = encode_tree(&node, &limits).map_err(|e| e.to_string())?;
    let path = TreePath::root();
    let paths: Vec<_> = node.entries.iter().map(|e| path.join(&e.name)).collect();
    let view = View::from_tree_paths(paths.clone());
    let walked = WalkedNode::new(
        path.clone(),
        root.clone(),
        node,
        view.coverage(&path),
        paths.iter().map(|p| view.coverage(p)).collect(),
    );
    let spine = SpineWalk::new(root, vec![walked], vec![], WalkStats::default())
        .map_err(|e| e.to_string())?;
    let (input, _) = project_view(&spine, &limits).map_err(|e| e.to_string())?;
    let descriptor = MethodDescriptor {
        name: "brit-gate:eprfs-live-corpus@1".into(),
        step: Some("gate:eprfs-live-corpus".into()),
        tools: Default::default(),
        flags: TARGETS.iter().map(|s| s.to_string()).collect(),
        params: Some(digest("driver")?),
        exec: None,
        embedder: None,
        view: paths,
        non_path_inputs: Default::default(),
        deterministic: true,
    };
    Ok(DerivationKey {
        method: descriptor.cid().map_err(|e| e.to_string())?,
        input: KeyInput::Projected(input),
    })
}

// The carrier admission rule compares the verdict against the build time
// floored to UTC seconds. Historical orchestrator receipts retain full precision.
fn observation_time(project: &str, built: &str) -> FlowResult<String> {
    if project != CORPUS {
        return Ok(built.into());
    }
    Ok(chrono::DateTime::parse_from_rfc3339(built)
        .map_err(invalid)?
        .with_timezone(&chrono::Utc)
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

impl CorpusReceipt {
    fn prepare(self, root: &Path, device: &str, gate: &Build) -> FlowResult<Request> {
        let node = serde_json::json!({"stepName":gate.step_name,"verdict":self.verdict});
        let (output, _) = BlobCid::encode_manifest(&node).map_err(invalid)?;
        let corpus = &self.verdict["corpus"];
        if output.as_cid().to_bytes() != gate.output_cid
            || self.verdict["exit"] != 0
            || corpus["commit"] != self.commit
            || corpus["closure"] != self.closure
        {
            return Err(invalid("corpus execution differs from signed Brit output"));
        }
        let value = serde_json::json!({
            "v":1, "full":true, "verdict":"pass", "bytes":"key",
            "project":self.project, "commit":self.commit, "closure":self.closure,
            "carry":corpus["carry"], "grant":corpus["grant"], "targets":corpus["targets"],
            "driver":corpus["driver"], "attestationId":self.attestation_id, "observedAt":gate.built_at,
        });
        check_corpus(&value).map_err(invalid)?;
        let key = corpus_key(&value).map_err(invalid)?;
        crate::flow::carry::check_publication(
            root,
            device,
            corpus["grant"].as_str().unwrap_or_default(),
            corpus["carry"].as_str().unwrap_or_default(),
            CORPUS,
            &self.closure,
            &self.commit,
        )?;
        let bytes = serde_json::to_vec(&value)?;
        let mut record = DerivationRecord {
            key,
            output: result_tree(&bytes)?,
            computed_by: gate.agent_id.clone(),
            basis: DerivationBasis::Computed,
            deterministic: true,
            witness: Witness::Attestation {
                epr: EprRef::new(format!("brit-build-ref:{}", gate.cid)),
            },
        };
        let locator = BlobCid::compute(&serde_json::to_vec(&record.key)?).to_string();
        let mut file = tempfile::NamedTempFile::new()?;
        file.write_all(&record.canonical_body().map_err(invalid)?)?;
        let path = file
            .path()
            .to_str()
            .ok_or_else(|| invalid("non-UTF8 body path"))?;
        let note = super::brit(
            root,
            &[
                "derivation",
                "put",
                "--device",
                device,
                "--key",
                &locator,
                "--body-file",
                path,
            ],
        )
        .map_err(invalid)?;
        record.witness = Witness::Attestation {
            epr: EprRef::new(format!("brit-derivation:{}", note.trim())),
        };
        Ok(Request {
            commit: self.commit,
            closure: self.closure,
            attestation_id: self.attestation_id,
            record,
            result_bytes: STANDARD.encode(bytes),
        })
    }
}

fn invalid(message: impl ToString) -> FlowError {
    FlowError::InvalidArguments(message.to_string())
}

fn result_matches(bytes: &[u8], commit: &str, expected: &BlobCid) -> FlowResult<()> {
    let result: serde_json::Value = serde_json::from_slice(bytes)?;
    if result["commit"] != commit
        || result["v"] != 1
        || result["verdict"] != "pass"
        || result["full"] != true
        || result["bytes"] != "key"
    {
        return Err(invalid(
            "result.json is not a full keyed pass on the gated commit",
        ));
    }
    let actual = result_tree(bytes)?;
    if &actual != expected {
        return Err(invalid(
            "result.json does not reproduce the signed output tree",
        ));
    }
    Ok(())
}

fn result_tree(bytes: &[u8]) -> FlowResult<BlobCid> {
    // capture_tree addresses a file leaf under the raw SHA-256 profile.
    let tree = TreeNode::new(vec![TreeEntry {
        name: b"result.json".to_vec(),
        kind: TreeEntryKind::File {
            blob: BlobCid::compute_raw(bytes).into(),
            executable: false,
        },
    }])
    .map_err(invalid)?;
    let (actual, _) = encode_tree(&tree, &TreeLimits::default()).map_err(invalid)?;
    Ok(actual)
}

pub(crate) fn record(root: &Path, input: impl Read) -> FlowResult<Cid> {
    let limit = eprfs_peer::MAX_EVENT_BYTES;
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("gate receipt exceeds the peer event limit"));
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes)?;
    let project = match value.get("project") {
        None => "orchestrator",
        Some(p) if p == CORPUS => CORPUS,
        _ => return Err(invalid("unsupported gate project")),
    };
    let commit = value["commit"].as_str().unwrap_or_default();
    let closure = value["closure"].as_str().unwrap_or_default();
    if !matches!(commit.len(), 40 | 64)
        || !commit.bytes().all(|b| b.is_ascii_hexdigit())
        || closure.len() != 64
        || !closure.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid("expected a full commit and gate closure"));
    }
    crate::flow::intend::served_store_guard(root)?;
    let standing =
        crate::actor::standing_here(root).ok_or_else(|| invalid("device has no standing"))?;
    let step = format!("gate:{project}");
    let attestation: BlobCid = serde_json::from_value(value["attestationId"].clone())?;
    let mut gate = verified_build(root, &step, commit, closure, &attestation)?;
    gate.built_at = observation_time(project, &gate.built_at)?;
    let request = if project == CORPUS {
        serde_json::from_slice::<CorpusReceipt>(&bytes)?.prepare(root, &standing.device, &gate)?
    } else {
        serde_json::from_slice::<Request>(&bytes)?
    };
    if gate.cid != request.attestation_id || gate.agent_id != request.record.computed_by {
        return Err(invalid("different gate and derivation signers"));
    }
    let record = &request.record;
    let Witness::Attestation { epr } = &record.witness else {
        return Err(invalid("missing Brit witness"));
    };
    let note: Cid = epr
        .as_str()
        .strip_prefix("brit-derivation:")
        .ok_or_else(|| invalid("missing derivation note CID"))?
        .parse()
        .map_err(invalid)?;
    if !record.deterministic
        || !matches!(record.basis, DerivationBasis::Computed)
        || !matches!(record.key.input, KeyInput::Projected(_))
    {
        return Err(invalid(
            "expected a deterministic Computed record over projected input",
        ));
    }
    let result = STANDARD.decode(&request.result_bytes).map_err(invalid)?;
    result_matches(&result, &request.commit, &record.output)?;

    let signed = signed_note(root, &standing.device, &gate.agent_id, record, &note)?;
    let occurred_at = crate::flow::commit_author_date(root, &request.commit)
        .ok_or_else(|| invalid("cannot date the verdict from the judged commit"))?;
    let seconds = gate.build_duration_ms as f64 / 1000.0;
    let mut slots = vec![
        "run:observation".into(),
        ".".into(),
        "reason:verdict".into(),
        "measure:gate-verdict@1".into(),
        "value:1".into(),
        "unit:verdicts".into(),
    ];
    for (name, value) in [
        ("project", project.into()),
        ("commit", request.commit),
        ("closure", request.closure),
        ("success", "true".into()),
        ("seconds", seconds.to_string()),
        ("observedAt", gate.built_at.clone()),
        ("attestationId", gate.cid.to_string()),
        ("agentId", gate.agent_id),
        ("derivationMethod", record.key.method.to_string()),
        ("derivationInput", record.key.input.cid().to_string()),
        ("derivationNote", note.to_string()),
        ("derivationBytes", STANDARD.encode(signed)),
        ("resultBytes", request.result_bytes),
    ] {
        slots.push(format!("env:{name}={value}"));
    }
    crate::peer::gate_class::append(&mut slots);
    if project == CORPUS {
        for field in ["carry", "grant"] {
            slots.push(format!(
                "env:{field}={}",
                value["verdict"]["corpus"][field]
                    .as_str()
                    .unwrap_or_default()
            ));
        }
    }
    let party = AgentRef(standing.subject);
    let event = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Produce,
        provider: party.clone(),
        receiver: party,
        resource: *record.output.as_cid(),
        quantity: Magnitude::Count {
            value: seconds,
            unit: "wall-s".into(),
        },
        process: None,
        in_scope_of: repository_scope(root)?,
        fulfills: vec![],
        satisfies: vec![],
        occurred_at,
        classified_as: slots,
    });
    super::crossing_fits(&event).map_err(invalid)?;
    // Every field is derived from immutable inputs. Retrying the same receipt has the same CID.
    let cid = event.cid()?;
    let mut transaction = LocalFlowStore::open(root)?.transaction()?;
    if !transaction
        .records()?
        .iter()
        .any(|(existing, _)| *existing == cid)
    {
        transaction.append(event)?;
    }
    Ok(cid)
}

fn verified_build(
    root: &Path,
    step: &str,
    commit: &str,
    closure: &str,
    attestation: &BlobCid,
) -> FlowResult<Build> {
    let note: serde_json::Value = serde_json::from_str(
        &super::brit(root, &["build", "get", "--step", step, "--commit", commit])
            .map_err(invalid)?,
    )?;
    let signer: serde_json::Value =
        serde_json::from_str(&super::brit(root, &["signer", "--json"]).map_err(invalid)?)?;
    check_build(note, step, commit, closure, attestation, &signer["agentId"])
}

fn check_build(
    note: serde_json::Value,
    step: &str,
    commit: &str,
    closure: &str,
    attestation: &BlobCid,
    signer: &serde_json::Value,
) -> FlowResult<Build> {
    if !crate::flow::walk::build_note_for_commit(&note, commit) {
        return Err(invalid("gate attestation lacks a matching signed commit"));
    }
    let gate: Build = serde_json::from_value(note)?;
    if &gate.cid != attestation
        || !gate.success
        || gate.step_name != step
        || gate.inputs_hash != closure
        || signer.as_str() != Some(gate.agent_id.as_str())
    {
        return Err(invalid(
            "record differs from this repository signer's successful gate attestation",
        ));
    }
    Ok(gate)
}

fn signed_note(
    root: &Path,
    device: &str,
    agent: &str,
    record: &DerivationRecord,
    note: &Cid,
) -> FlowResult<Vec<u8>> {
    // Ark files its Brit note under the fixed-order JSON encoding of the task's key.
    // The artifact fetch channel uses a different locator (DAG-CBOR).
    let locator = BlobCid::compute(&serde_json::to_vec(&record.key)?).to_string();
    let shown: serde_json::Value = serde_json::from_str(
        &super::brit(
            root,
            &[
                "derivation",
                "show",
                "--device",
                device,
                "--key",
                &locator,
                &note.to_string(),
            ],
        )
        .map_err(invalid)?,
    )?;
    if shown["cid"] != note.to_string()
        || shown["signerKey"] != format!("ed01{}", agent)
        || shown["bodyHex"] != eprfs_meta::hex_lower(&record.canonical_body().map_err(invalid)?)
    {
        return Err(invalid(
            "Brit's verified derivation differs from the native result",
        ));
    }
    // Read exactly the verified note from the device ref. Pin its object before the size check.
    let spec = format!(
        "refs/notes/brit/devices/{}/derivation:{locator}/{note}",
        device.replace(':', "%3A")
    );
    let oid = super::git_ok(root, &["rev-parse", "--verify", &spec]).map_err(invalid)?;
    let oid = oid.trim();
    let size = super::git_ok(root, &["cat-file", "-s", oid]).map_err(invalid)?;
    let size: usize = size.trim().parse().map_err(invalid)?;
    if size > eprfs_peer::MAX_EVENT_BYTES {
        return Err(invalid("derivation note exceeds the peer event limit"));
    }
    let raw =
        crate::process::build_command("git", &["cat-file", "blob", oid], root, &[]).output()?;
    if !raw.status.success() || BlobCid::compute(&raw.stdout).as_cid() != note {
        return Err(invalid("stored signed note differs from its verified CID"));
    }
    Ok(raw.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Bytes and output root from an Ark run. The trailing newline belongs to the leaf.
    const COMMIT: &str = "fbac5e8a8a0f47e61abee09f35d0693c9621cc80";
    const RESULT: &str = r#"{"v":1,"commit":"fbac5e8a8a0f47e61abee09f35d0693c9621cc80","inventory":"7fcbbb7f4cdc094fcadfea871c91beeff8ed002a9124cc9fa49b87021ec79f9d","packages":"d091cb80604e294fefb8dc47c7fd0f5add71372d4df2d613568c580e05f810ea","node":"v24.18.1","bytes":"key","why":[],"full":true,"groups":[{"runner":"node","files":67,"status":0,"signal":null},{"runner":"node","files":24,"status":0,"signal":null}],"findings":[],"verdict":"pass"}
"#;

    #[test]
    fn produce_refuses_a_verified_green_copied_to_another_commit() {
        // Brit has verified the signature. Keep every field fixed and vary only the attachment.
        let cid = BlobCid::compute(b"gate");
        let closure = "a".repeat(64);
        let signer = serde_json::json!("b".repeat(64));
        let step = "gate:orchestrator";
        let note = serde_json::json!({
            "cid": cid, "stepName": step, "inputsHash": closure, "agentId": signer,
            "builtAt": "2026-12-20T10:00:00Z", "buildDurationMs": 1, "success": true,
            "epoch": 3, "commit": COMMIT
        });
        let check = |attached| check_build(note.clone(), step, attached, &closure, &cid, &signer);
        assert!(check(COMMIT).is_ok());
        let err = check(&"c".repeat(40)).err().unwrap();
        assert!(err.to_string().contains("matching signed commit"));
    }

    #[test]
    fn corpus_observation_matches_carrier_admission_precision() {
        let built = "2026-12-15T18:20:10.454480670+01:00";
        assert_eq!(
            observation_time(CORPUS, built).unwrap(),
            "2026-12-15T17:20:10Z"
        );
        assert_eq!(observation_time("orchestrator", built).unwrap(), built);
        assert!(observation_time(CORPUS, "invalid").is_err());
    }

    #[test]
    fn corpus_requires_all_five_positive_counts_and_both_links() {
        let cid = "bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y";
        let mut result =
            serde_json::json!({"project":super::CORPUS, "targets":{}, "carry":cid, "grant":cid});
        for name in super::TARGETS {
            assert!(super::check_corpus(&result).is_err());
            result["targets"][name] = 1.into();
        }
        assert!(super::check_corpus(&result).is_ok());
        for name in super::TARGETS {
            result["targets"][name] = 0.into();
            assert!(super::check_corpus(&result).is_err());
            result["targets"][name] = 1.into();
        }
        for field in ["carry", "grant"] {
            result[field] = "bad".into();
            assert!(super::check_corpus(&result).is_err());
            result[field] = cid.into();
        }
    }

    #[test]
    fn signed_tree_binds_the_bytes_and_the_judged_commit() {
        let output =
            BlobCid::parse("bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y").unwrap();
        assert!(result_matches(RESULT.as_bytes(), COMMIT, &output).is_ok());
        assert!(result_matches(RESULT.trim_end().as_bytes(), COMMIT, &output).is_err());
        assert!(result_matches(RESULT.as_bytes(), "wrong commit", &output).is_err());
    }
}
