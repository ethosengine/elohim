//! Record one native named-suite output as a Produce on the existing gate verdict channel.
//! Brit verifies both local notes. The signed result tree contains the exact result.json
//! bytes that cross with the record, so the consumer can check the output independently.
use crate::flow::ledger_view::LocalFlowStore;
use std::{io::Read, path::Path};

use base64::{engine::general_purpose::STANDARD, Engine};
use cid::Cid;
use elohim_epr_rea::{AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb};
use eprfs_core::{
    encode_tree, BlobCid, DerivationBasis, DerivationRecord, KeyInput, TreeEntry, TreeEntryKind,
    TreeLimits, TreeNode, Witness,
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
    success: bool,
    inputs_hash: String,
    agent_id: String,
    built_at: String,
    build_duration_ms: u64,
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
    if &actual != expected {
        return Err(invalid(
            "result.json does not reproduce the signed output tree",
        ));
    }
    Ok(())
}

pub(crate) fn record(root: &Path, input: impl Read) -> FlowResult<Cid> {
    let limit = eprfs_peer::MAX_EVENT_BYTES;
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("gate receipt exceeds the peer event limit"));
    }
    let request: Request = serde_json::from_slice(&bytes)?;
    if !matches!(request.commit.len(), 40 | 64)
        || !request.commit.bytes().all(|b| b.is_ascii_hexdigit())
        || request.closure.len() != 64
        || !request.closure.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid("expected a full commit and gate closure"));
    }
    crate::flow::intend::served_store_guard(root)?;
    let standing =
        crate::actor::standing_here(root).ok_or_else(|| invalid("device has no standing"))?;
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
    let gate = verified_build(root, &request)?;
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
        ("project", "orchestrator".into()),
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

fn verified_build(root: &Path, request: &Request) -> FlowResult<Build> {
    let gate: Build = serde_json::from_str(
        &super::brit(
            root,
            &[
                "build",
                "get",
                "--step",
                "gate:orchestrator",
                "--commit",
                &request.commit,
            ],
        )
        .map_err(invalid)?,
    )?;
    let signer: serde_json::Value =
        serde_json::from_str(&super::brit(root, &["signer", "--json"]).map_err(invalid)?)?;
    if gate.cid != request.attestation_id
        || !gate.success
        || gate.step_name != "gate:orchestrator"
        || gate.inputs_hash != request.closure
        || gate.agent_id != request.record.computed_by
        || signer["agentId"] != gate.agent_id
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
    fn signed_tree_binds_the_bytes_and_the_judged_commit() {
        let output =
            BlobCid::parse("bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y").unwrap();
        assert!(result_matches(RESULT.as_bytes(), COMMIT, &output).is_ok());
        assert!(result_matches(RESULT.trim_end().as_bytes(), COMMIT, &output).is_err());
        assert!(result_matches(RESULT.as_bytes(), "wrong commit", &output).is_err());
    }
}
