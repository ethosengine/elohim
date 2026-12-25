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
    /// The reds this run was started to answer, each `<device>/<CID>`. Naming one says that the run was
    /// made afresh, knowing it.
    #[serde(default)]
    answers: Vec<String>,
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

/// A project whose carried green crosses as a typed, signed derivation. The list is closed.
pub(crate) struct CarriedProject {
    pub(crate) name: &'static str,
    /// Each target the run must report with a count above zero.
    targets: &'static [&'static str],
    /// A measurement: it is signed `under-grant`, which no reuse reader accepts, and its verdict
    /// says nothing about whether a commit passes its gates.
    measure: bool,
    /// A measurement of the household running on the carrier: its result names that household.
    household: bool,
}

const CORPUS: CarriedProject = CarriedProject {
    name: "eprfs-live-corpus",
    targets: &[
        "flow_cites",
        "flow_scope",
        "live_manifest_integrity",
        "feedback_judge",
        "feedback_readings",
    ],
    measure: false,
    household: false,
};
const BUILD_FORECAST: CarriedProject = CarriedProject {
    name: "measure-build-forecast",
    targets: &["scenarios"],
    measure: true,
    household: false,
};
const HOUSEHOLD_PEERS: CarriedProject = CarriedProject {
    name: "measure-household-peers",
    targets: &["scenarios"],
    measure: true,
    household: true,
};

pub(crate) fn carried_project(name: &str) -> Option<&'static CarriedProject> {
    [&CORPUS, &BUILD_FORECAST, &HOUSEHOLD_PEERS]
        .into_iter()
        .find(|project| project.name == name)
}

/// Whether `name` is exactly a project of the measure class.
pub(crate) fn is_measure(name: &str) -> bool {
    carried_project(name).is_some_and(|project| project.measure)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CarriedReceipt {
    project: String,
    commit: String,
    closure: String,
    attestation_id: BlobCid,
    verdict: serde_json::Value,
}

impl CarriedProject {
    pub(crate) fn check(&self, result: &serde_json::Value) -> Result<(), String> {
        let is_cid = |field: &str| {
            result[field]
                .as_str()
                .is_some_and(|v| v.parse::<Cid>().is_ok())
        };
        // Only a measurement names a view. Those signed before views were named have none, and no
        // measurement of a household is that old.
        let view_holds = result.get("view").map_or(!self.household, is_digest);
        if self.measure && !view_holds {
            return Err(format!("invalid {} view", self.name));
        }
        if self.household && !is_household(&result["household"]) {
            return Err(format!("invalid {} household", self.name));
        }
        if result["project"] != self.name
            || result["targets"].as_object().map(|m| m.len()) != Some(self.targets.len())
            || self
                .targets
                .iter()
                .any(|name| result["targets"][*name].as_u64().unwrap_or(0) == 0)
            || !is_cid("carry")
            || !is_cid("grant")
        {
            return Err(format!(
                "invalid {} targets or carry identifiers",
                self.name
            ));
        }
        Ok(())
    }

    /// The household a checked result of this project names; `None` for a project of any other kind.
    pub(crate) fn household(&self, result: &serde_json::Value) -> Option<serde_json::Value> {
        self.household.then(|| result["household"].clone())
    }

    /// What the signed record rests on for a run under `grant`.
    fn basis(&self, grant: &str) -> DerivationBasis {
        if self.measure {
            DerivationBasis::UnderGrant {
                grant: grant.into(),
            }
        } else {
            DerivationBasis::Computed
        }
    }
}

/// Whether `value` is a SHA-256 digest in lowercase hex.
fn is_digest(value: &serde_json::Value) -> bool {
    value
        .as_str()
        .and_then(crate::device_key::hex_decode_lower)
        .is_some_and(|bytes| bytes.len() == 32)
}

/// Whether `value` names a household and nothing else: `{"peers":{"<name>":"<transport id>"}}`, two
/// to sixteen peers, each with an id of its own. A URL, a path or a further field is refused,
/// because the result crosses to other devices. The JavaScript side is `household.mjs`.
fn is_household(value: &serde_json::Value) -> bool {
    let Some(peers) = value
        .as_object()
        .filter(|fields| fields.len() == 1)
        .and_then(|fields| fields.get("peers"))
        .and_then(serde_json::Value::as_object)
    else {
        return false;
    };
    let ids: std::collections::BTreeSet<&str> = peers
        .values()
        .filter_map(serde_json::Value::as_str)
        .filter(|id| {
            (20..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .collect();
    (2..=16).contains(&peers.len())
        && ids.len() == peers.len()
        && peers
            .keys()
            .all(|name| crate::flow::carry::is_peer_name(name))
}

// A flat whole-tree projection. material.json is the exact canonical gate material:
// Brit's inputsHash already is its raw SHA-256 digest. The second leaf identifies
// the particular execution, so different grants and build notes cannot alias.
// The result's `view` and `household` stay out: a reader that does not know one rebuilds this key too.
pub(crate) fn carried_key(
    project: &CarriedProject,
    value: &serde_json::Value,
) -> Result<DerivationKey, String> {
    use eprfs_core::{
        project_view, MethodDescriptor, SpineWalk, TreePath, View, WalkStats, WalkedNode,
    };
    let digest = |field: &str| -> Result<BlobCid, String> {
        let hex = value[field].as_str().ok_or("missing digest")?;
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("invalid {} {field}", project.name));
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
        name: format!("brit-gate:{}@1", project.name),
        step: Some(format!("gate:{}", project.name)),
        tools: Default::default(),
        flags: project.targets.iter().map(|s| s.to_string()).collect(),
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
fn observation_time(carried: bool, built: &str) -> FlowResult<String> {
    if !carried {
        return Ok(built.into());
    }
    Ok(chrono::DateTime::parse_from_rfc3339(built)
        .map_err(invalid)?
        .with_timezone(&chrono::Utc)
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

impl CarriedReceipt {
    fn prepare(
        self,
        project: &CarriedProject,
        root: &Path,
        device: &str,
        gate: &Build,
    ) -> FlowResult<Request> {
        let node = serde_json::json!({"stepName":gate.step_name,"verdict":self.verdict});
        let (output, _) = BlobCid::encode_manifest(&node).map_err(invalid)?;
        let run = &self.verdict["corpus"];
        if output.as_cid().to_bytes() != gate.output_cid
            || self.verdict["exit"] != 0
            || run["commit"] != self.commit
            || run["closure"] != self.closure
        {
            return Err(invalid("carried execution differs from signed Brit output"));
        }
        let mut value = serde_json::json!({
            "v":1, "full":true, "verdict":"pass", "bytes":"key",
            "project":self.project, "commit":self.commit, "closure":self.closure,
            "carry":run["carry"], "grant":run["grant"], "targets":run["targets"],
            "driver":run["driver"], "attestationId":self.attestation_id, "observedAt":gate.built_at,
        });
        if project.measure {
            // Readers accept an older record without a view; nothing new is signed without one.
            // Its publisher (gate-runner.mjs) has compared it with the view the closure was keyed on.
            let view = run.get("view").ok_or_else(|| {
                invalid(format!("a new {} receipt must name its view", project.name))
            })?;
            value["view"] = view.clone();
        }
        if let Some(household) = project.household(run) {
            value["household"] = household;
        }
        project.check(&value).map_err(invalid)?;
        let key = carried_key(project, &value).map_err(invalid)?;
        let grant = run["grant"].as_str().unwrap_or_default();
        crate::flow::carry::check_publication(
            root,
            device,
            grant,
            run["carry"].as_str().unwrap_or_default(),
            project.name,
            &self.closure,
            &self.commit,
        )?;
        let bytes = serde_json::to_vec(&value)?;
        let mut record = DerivationRecord {
            key,
            output: result_tree(&bytes)?,
            computed_by: gate.agent_id.clone(),
            basis: project.basis(grant),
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
            answers: Vec::new(),
        })
    }
}

fn invalid(message: impl ToString) -> FlowError {
    FlowError::InvalidArguments(message.to_string())
}

/// The slots of a run that answers `reds`: none for a run that was asked to answer nothing.
fn answer_slots(reds: &[String]) -> FlowResult<Vec<String>> {
    let mut slots = Vec::new();
    for red in reds {
        let named = red.split_once('/').is_some_and(|(device, cid)| {
            device.starts_with("did:key:z")
                && device[8..].bytes().all(|b| b.is_ascii_alphanumeric())
                && cid
                    .parse::<Cid>()
                    .is_ok_and(|parsed| parsed.to_string() == cid)
        });
        if !named {
            return Err(invalid(format!("`{red}` is no name of a red")));
        }
        slots.push(format!("env:answers={red}"));
    }
    slots.sort();
    slots.dedup();
    if !slots.is_empty() {
        slots.insert(0, "env:run=fresh".into());
    }
    Ok(slots)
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
    let carried = match value.get("project") {
        None => None,
        Some(name) => Some(
            name.as_str()
                .and_then(carried_project)
                .ok_or_else(|| invalid("unsupported gate project"))?,
        ),
    };
    let project = carried.map_or("orchestrator", |carried| carried.name);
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
    gate.built_at = observation_time(carried.is_some(), &gate.built_at)?;
    let run = &value["verdict"]["corpus"];
    let request = match carried {
        Some(carried) => serde_json::from_slice::<CarriedReceipt>(&bytes)?.prepare(
            carried,
            root,
            &standing.device,
            &gate,
        )?,
        None => serde_json::from_slice::<Request>(&bytes)?,
    };
    let basis = carried.map_or(DerivationBasis::Computed, |carried| {
        carried.basis(run["grant"].as_str().unwrap_or_default())
    });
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
        || record.basis != basis
        || !matches!(record.key.input, KeyInput::Projected(_))
    {
        return Err(invalid(
            "expected a deterministic record of this gate's basis over projected input",
        ));
    }
    let answers = answer_slots(&request.answers)?;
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
    slots.extend(answers);
    crate::peer::gate_class::append(&mut slots);
    if carried.is_some() {
        for field in ["carry", "grant"] {
            slots.push(format!(
                "env:{field}={}",
                run[field].as_str().unwrap_or_default()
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
    fn a_run_names_the_reds_it_answers_and_nothing_else() {
        let cid = |of: &[u8]| BlobCid::compute(of).to_string();
        let red = |of: &[u8]| format!("did:key:z6MkOne/{}", cid(of));
        assert!(answer_slots(&[]).unwrap().is_empty());
        let (one, two) = (red(b"one"), red(b"two"));
        let mut want = vec![format!("env:answers={one}"), format!("env:answers={two}")];
        want.sort();
        want.insert(0, "env:run=fresh".into());
        assert_eq!(answer_slots(&[two, one.clone(), one]).unwrap(), want);
        for wrong in [
            String::new(),
            cid(b"one"),
            "did:key:z6MkOne/".into(),
            format!("did:key:z6Mk=One/{}", cid(b"one")),
            format!("someone/{}", cid(b"one")),
            format!("{} ", red(b"one")),
        ] {
            assert!(
                answer_slots(&[red(b"two"), wrong.clone()]).is_err(),
                "{wrong}"
            );
        }
    }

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
            observation_time(true, built).unwrap(),
            "2026-12-15T17:20:10Z"
        );
        assert_eq!(observation_time(false, built).unwrap(), built);
        assert!(observation_time(true, "invalid").is_err());
    }

    #[test]
    fn a_carried_green_requires_every_positive_count_and_both_links() {
        let cid = "bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y";
        for project in [&CORPUS, &BUILD_FORECAST] {
            let mut result =
                serde_json::json!({"project":project.name, "targets":{}, "carry":cid, "grant":cid});
            for name in project.targets {
                assert!(project.check(&result).is_err());
                result["targets"][name] = 1.into();
            }
            assert!(project.check(&result).is_ok());
            for name in project.targets {
                result["targets"][name] = 0.into();
                assert!(project.check(&result).is_err());
                result["targets"][name] = 1.into();
            }
            result["targets"]["another"] = 1.into();
            assert!(project.check(&result).is_err());
            result["targets"].as_object_mut().unwrap().remove("another");
            for field in ["carry", "grant"] {
                result[field] = "bad".into();
                assert!(project.check(&result).is_err());
                result[field] = cid.into();
            }
        }
    }

    #[test]
    fn a_view_may_be_absent_and_is_otherwise_a_lowercase_digest() {
        let cid = "bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y";
        let mut result = serde_json::json!({
            "project":BUILD_FORECAST.name, "targets":{"scenarios":1}, "carry":cid, "grant":cid
        });
        assert!(BUILD_FORECAST.check(&result).is_ok());
        result["view"] = "0f".repeat(32).into();
        assert!(BUILD_FORECAST.check(&result).is_ok());
        for wrong in [
            serde_json::Value::Null,
            1.into(),
            "".into(),
            "0F".repeat(32).into(),
            "0f".repeat(31).into(),
            "0f".repeat(33).into(),
            "0g".repeat(32).into(),
            format!("{}\n", "0f".repeat(32)).into(),
        ] {
            result["view"] = wrong.clone();
            let error = BUILD_FORECAST.check(&result).unwrap_err();
            assert_eq!(error, "invalid measure-build-forecast view", "{wrong}");
        }
        // Only a measurement names a view: in another project's result the word means nothing.
        let mut corpus = serde_json::json!({
            "project":CORPUS.name, "carry":cid, "grant":cid, "view":null,
            "targets":{"flow_cites":1, "flow_scope":1, "live_manifest_integrity":1,
                "feedback_judge":1, "feedback_readings":1}
        });
        assert_eq!(CORPUS.check(&corpus), Ok(()));
        corpus["view"] = "not a digest".into();
        assert_eq!(CORPUS.check(&corpus), Ok(()));
    }

    #[test]
    fn a_household_measurement_names_its_peers_and_nothing_else() {
        let cid = "bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y";
        let id = |letter: &str| format!("12D3KooW{}", letter.repeat(44));
        let result = |household: serde_json::Value| {
            serde_json::json!({
                "project":HOUSEHOLD_PEERS.name, "targets":{"scenarios":1}, "carry":cid,
                "grant":cid, "household":household, "view":"0f".repeat(32)
            })
        };
        let named = serde_json::json!({"peers":{"james":id("A"), "jessica":id("B")}});
        assert_eq!(HOUSEHOLD_PEERS.check(&result(named.clone())), Ok(()));
        assert_eq!(
            HOUSEHOLD_PEERS.household(&result(named.clone())),
            Some(named.clone())
        );
        for wrong in [
            serde_json::Value::Null,
            serde_json::json!({}),
            serde_json::json!({"peers":{}}),
            serde_json::json!({"peers":{"james":id("A")}}),
            serde_json::json!({"peers":{"james":id("A"), "jessica":id("A")}}),
            serde_json::json!({"peers":{"james":id("A"), "Jessica":id("B")}}),
            serde_json::json!({"peers":{"james":id("A"), "jessica":"short"}}),
            serde_json::json!({"peers":{"james":id("A"), "jessica":"http://localhost:8091/x"}}),
            serde_json::json!({"peers":{"james":id("A"), "jessica":7}}),
            serde_json::json!({"peers":{"james":id("A"), "jessica":id("B")}, "dir":"/home"}),
        ] {
            assert_eq!(
                HOUSEHOLD_PEERS.check(&result(wrong.clone())),
                Err("invalid measure-household-peers household".into()),
                "{wrong}"
            );
        }
        // Without a view nothing says that the run was held to the commit it names.
        let mut unseen = result(named.clone());
        unseen.as_object_mut().unwrap().remove("view");
        assert_eq!(
            HOUSEHOLD_PEERS.check(&unseen),
            Err("invalid measure-household-peers view".into())
        );
        // No other project's result names one, and an older record without the word still checks.
        let mut other = result(named);
        other["project"] = BUILD_FORECAST.name.into();
        assert_eq!(BUILD_FORECAST.check(&other), Ok(()));
        assert_eq!(BUILD_FORECAST.household(&other), None);
    }

    #[test]
    fn only_a_measure_is_signed_under_its_grant() {
        assert_eq!(CORPUS.basis("a-grant"), DerivationBasis::Computed);
        let grant = "a-grant".to_string();
        assert_eq!(
            BUILD_FORECAST.basis("a-grant"),
            DerivationBasis::UnderGrant { grant }
        );
        assert!(is_measure("measure-build-forecast"));
        assert!(is_measure("measure-household-peers"));
        for name in ["eprfs-live-corpus", "eprfs", "measure-eprfs", ""] {
            assert!(!is_measure(name), "{name}");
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
