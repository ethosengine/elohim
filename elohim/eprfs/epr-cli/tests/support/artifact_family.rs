//! K3 exercises the real queue, descriptor draw, daemon key check and install.
//! Synthetic custody and inline requirements are folded locally, as in the
//! input tests. Two loopback daemons serve the method and payload on demand.
//! The target names are marker bytes. No downloaded code is executed.
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use eprfs_core::{DerivationBasis, DerivationRecord, Witness};
use eprfs_peer::{put_local_blob_with, put_method_record, LocalBlobContext};
use host_contract::{names::axis, AxisId, AxisValue, BundleSpec, X86_64_V2, X86_64_V3};
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn serve(device: &Device, dir: &Path, peer: Option<&str>) -> (Server, String) {
    let mut command = device.command();
    command
        .current_dir(device.root())
        .env("EPR_PEER_RELAYS", "off")
        .env("BIN_STORE", device.config.path().join("bins"))
        .env("ELOHIM_STATE_DIR", device.config.path().join("state"))
        .env_remove("EPR_INSTALL_ROOTS")
        .args(["peer", "serve", "--root"])
        .arg(device.root())
        .arg("--policy")
        .arg(dir.join("policy.json"))
        .arg("--install-root")
        .arg(dir)
        .args(["--listen", "127.0.0.1:0"])
        .stdout(Stdio::piped());
    if let Some(address) = peer {
        command.args(["--peer", address]);
    }
    let mut server = Server(command.spawn().unwrap());
    let stdout = server.0.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.starts_with(elohim_epr_cli::peer::SERVING_LINE) {
                let _ = tx.send(line);
            }
        }
    });
    let line = rx
        .recv_timeout(Duration::from_secs(15))
        .expect("peer ready");
    let socket = line
        .split_once(" on ")
        .unwrap()
        .1
        .split([',', ' '])
        .next()
        .unwrap();
    (server, format!("{}@{socket}", device.node_id()))
}

fn publish(
    device: &Device,
    method: &MethodDescriptor,
    local: &DerivationKey,
    level: BundleSpec,
) -> BlobCid {
    let mut variant = method.clone();
    variant
        .non_path_inputs
        .insert("target.isa".into(), level.name.into());
    variant
        .non_path_inputs
        .insert("target.cflags".into(), format!("-march={}", level.name));
    let key = DerivationKey {
        method: variant.cid().unwrap(),
        input: local.input.clone(),
    };
    let cid = eprfs_peer::key_cid(&key).unwrap();
    let family = variant.family_cid().unwrap();
    assert_eq!(family, method.family_cid().unwrap());
    let requirements = serde_json::to_vec(&serde_json::json!([
        {"axis":"arch","predicate":{"kind":"equal","value":"x86_64"},"source":"extracted"},
        {"axis":"isa.x86","predicate":{"kind":"subset","value":level.features},"source":"declared"},
        {"axis":"os","predicate":{"kind":"equal","value":"linux"},"source":"extracted"}
    ]))
    .unwrap();
    let body = level.name.as_bytes();
    let output = BlobCid::compute_bytes(body);
    let record = DerivationRecord {
        key: key.clone(),
        output: output.clone(),
        computed_by: AGENT_ID.into(),
        basis: DerivationBasis::Computed,
        deterministic: false,
        witness: Witness::Attestation {
            epr: "brit-build-ref:mesh-build:elohim-storage@0123456789abcdef".into(),
        },
    };
    let context = LocalBlobContext {
        custodian: AgentRef(device.key.did_key()),
        in_scope_of: atom_cid(&"repo-scope").unwrap(),
        occurred_at: "2026-11-08T12:00:00Z".into(),
        crossing: Some(("artifact-produce@1".into(), "produce".into())),
    };
    let extra = vec![
        "basis-key:git-tree".into(),
        "env:project=elohim-storage".into(),
        format!("env:method={}", key.method),
        format!("env:input={}", key.input.cid()),
        format!("env:family={family}"),
        format!("env:key={cid}"),
        format!("env:output={output}"),
        format!("env:bytes={}", body.len()),
        "env:commit=0123456789abcdef".into(),
        format!("env:agentId={AGENT_ID}"),
        "env:reach=self".into(),
        format!("env:requires={}", BlobCid::compute_bytes(&requirements)),
        format!("env:requires-doc={}", URL_SAFE_NO_PAD.encode(requirements)),
    ];
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let store = eprfs_peer::open_payload_store(&device.payload()).unwrap();
        let mut flow = SidecarFlowStore::open(device.root()).unwrap();
        put_method_record(store.as_ref(), &variant).await.unwrap();
        put_local_blob_with(
            store.as_ref(),
            &mut flow,
            record,
            body.into(),
            &context,
            extra,
        )
        .await
        .unwrap();
    });
    cid
}

#[test]
fn family_fetch_installs_only_the_host_variant_through_the_daemon() {
    let host = ark_supervisor::host::observe_host();
    let Some(AxisValue::Names(features)) = host.observed(&AxisId(axis::ISA_X86.into())) else {
        panic!("x86 features unavailable")
    };
    let expected = [X86_64_V3, X86_64_V2]
        .into_iter()
        .find(|level| level.features.iter().all(|f| features.contains(*f)));
    let (_keys, producer, receiver) = household();
    let scratch = TempDir::new().unwrap();
    let dir = scratch.path();
    let policy = serde_json::json!({"berth":{
        "channel":{"crosses":{"artifact-produce@1":["produce"]}},
        "artifacts":{"serves":{"mesh-build":["steward"]},"discloseMethod":["mesh-build"]}
    }});
    std::fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
    let (path, method) = method_file(dir, &["crate"]);
    let local = elohim_epr_cli::artifact::closure_key(receiver.root(), &method).unwrap();
    let source = elohim_epr_cli::artifact::closure_key(producer.root(), &method).unwrap();
    assert_eq!(source.key.input, local.key.input);
    let v3 = publish(&producer, &method, &source.key, X86_64_V3);
    let v2 = publish(&producer, &method, &source.key, X86_64_V2);
    assert_ne!(v2, v3);
    let rows = events(producer.root());
    assert_eq!(rows.len(), 2);
    fold_inputs(&receiver, &producer.key.did_key(), rows);
    let (_a, address) = serve(&producer, dir, None);
    let (_b, _) = serve(&receiver, dir, Some(&address));
    let listed = receiver.epr(&[
        "artifact",
        "holders",
        "--family",
        &method.family_cid().unwrap().to_string(),
        "--repo",
        receiver.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(listed.status.success(), "{}", text(&listed));
    let listing: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    let variants = listing["variants"].as_array().unwrap();
    assert_eq!(variants.len(), 2, "{listing}");
    for key in [&v2, &v3] {
        let row = variants
            .iter()
            .find(|v| v["key"] == key.to_string())
            .unwrap();
        assert!(row["requires"]["Unanimous"].is_string(), "{row}");
    }
    let dest = dir.join("drawn");
    let result = receiver
        .command()
        .args(["artifact", "fetch", "--method"])
        .arg(path)
        .arg("--repo")
        .arg(receiver.root())
        .arg("--dest")
        .arg(&dest)
        .args(["--json", "--total", "30"])
        .output()
        .unwrap();
    let Some(expected) = expected else {
        assert_eq!(result.status.code(), Some(3), "{}", text(&result));
        assert!(
            text(&result).contains("no admitted variant"),
            "{}",
            text(&result)
        );
        assert!(!dest.exists());
        return;
    };
    assert!(result.status.success(), "{}", text(&result));
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let selected = if expected.name == X86_64_V2.name {
        &v2
    } else {
        &v3
    };
    assert_ne!(&local.key_cid, selected);
    assert_eq!(report["requestedKey"], local.key_cid.to_string());
    assert_eq!(report["family"], method.family_cid().unwrap().to_string());
    assert_eq!(report["keyCid"], selected.to_string());
    assert_eq!(report["authority"]["kind"], "derivation");
    assert_eq!(report["authority"]["keyCid"], selected.to_string());
    assert!(report["use"].is_string(), "{report}");
    assert_eq!(
        report["output"],
        BlobCid::compute_bytes(expected.name.as_bytes()).to_string()
    );
    assert_eq!(
        report["fetchedFrom"],
        serde_json::json!([producer.key.did_key()])
    );
    assert_eq!(report["bytesFetched"], expected.name.len());
    assert_eq!(report["chunksFetched"], 1);
    assert_eq!(report["chunksResumed"], 0);
    assert_eq!(std::fs::read(dest).unwrap(), expected.name.as_bytes());
    // A correct final file alone cannot exclude an unnecessary second draw.
    let other = if selected == &v2 {
        X86_64_V3
    } else {
        X86_64_V2
    };
    let unwanted = BlobCid::compute_bytes(other.name.as_bytes()).to_string();
    let wanted = report["output"].as_str().unwrap().to_owned();
    // The server records its draw independently of the client completing its install.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let served: Vec<_> = events(producer.root())
            .into_iter()
            .filter(|event| event.classified_as.iter().any(|slot| slot == "serve-blob"))
            .map(|event| event.classified_as)
            .collect();
        assert!(
            !served.iter().any(|slots| slots.contains(&unwanted)),
            "{served:?}"
        );
        if served.iter().any(|slots| slots.contains(&wanted)) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "missing serve for {wanted}: {served:?}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    refuse_original_key(&receiver, &report, dir);
    eprintln!("K3 host={} v2={v2} v3={v3} fetch={report}", expected.name);
}

/// Reuse a successful draw's actual key, output and holder. Queue a fresh
/// install with the original miss CID in place of the reconstructed key CID.
/// The filename is derived *after* the substitution, so only the daemon's
/// independent key check can explain this particular refusal.
fn refuse_original_key(receiver: &Device, report: &serde_json::Value, dir: &Path) {
    use elohim_epr_cli::{artifact::wait_for_answer, flow::repository::repository_scope};
    use eprfs_peer::{
        fetch_done_path, fetch_queue_dir, fetch_request_path, write_queue_file, FetchAuthority,
        FetchGap, FetchTransport, RequestedHolder,
    };

    let mut authority: FetchAuthority =
        serde_json::from_value(report["authority"].clone()).unwrap();
    let FetchAuthority::Derivation { key_cid, .. } = &mut authority else {
        panic!("expected a derivation")
    };
    *key_cid = serde_json::from_value(report["requestedKey"].clone()).unwrap();
    let request = FetchRequest {
        nonce: FetchRequest::fresh_nonce(),
        conformance_copy: false,
        update_bytes: None,
        inputs_only: false,
        document: None,
        authority,
        output: serde_json::from_value(report["output"].clone()).unwrap(),
        expect_output: None,
        holders: vec![RequestedHolder {
            device: report["fetchedFrom"][0].as_str().unwrap().to_owned(),
            manifest: serde_json::from_value(report["manifest"].clone()).unwrap(),
        }],
        dest: dir.join("wrong-key"),
        scope: repository_scope(receiver.root()).unwrap().to_string(),
        transport: FetchTransport::Tier,
        stall_s: 5,
        total_s: 10,
    };
    let queue = fetch_queue_dir(&receiver.config.path().join("epr/peer"));
    let stem = request.stem();
    let done = fetch_done_path(&queue, &stem);
    let uses = || {
        events(receiver.root())
            .into_iter()
            .filter(|e| e.action == ReaVerb::Use)
            .count()
    };
    let before = uses();
    write_queue_file(&fetch_request_path(&queue, &stem), &request).unwrap();
    let answer = wait_for_answer(&done, &FetchFor::of(&request), Duration::from_secs(15));
    assert!(
        matches!(&answer, Some(FetchDone::Gap {
        gap: FetchGap::InstallRefused { reason, .. }, ..
    }) if reason.contains("key and nonce")),
        "{answer:?}"
    );
    assert!(!request.dest.try_exists().unwrap());
    assert_eq!(uses(), before);
    eprintln!("K3 original key refused, no install or additional Use");
}
