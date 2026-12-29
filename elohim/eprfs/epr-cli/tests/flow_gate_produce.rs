//! `epr flow gate-produce` for a carried measurement, through the binary: a green on a live
//! granted claim is signed with basis `under-grant` and written as one Produce; a red, or a grant
//! that no longer stands, signs nothing and writes nothing. A sibling then reads the record with
//! `epr peer verdicts` and cannot draw on it with `epr flow gate-use`.
#![cfg(feature = "peer")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{DateTime, TimeDelta, Utc};
use cid::Cid;
use elohim_epr::signature::{signing_transcript, Multikey};
use elohim_epr_cli::actor::{device_authorize, device_bind, device_endpoint, device_enroll};
use elohim_epr_cli::device_key::{DeviceKey, DEVICE_KEY_ENV};
use elohim_epr_rea::{atom_cid, FlowEvent, FlowRecord, FlowStore, ReaVerb, SidecarFlowStore};
use eprfs_core::{BlobCid, DerivationBasis, DerivationRecord, EprRef, Witness};
use serde_json::{json, Value};
use tempfile::TempDir;

#[path = "support/artifact_elf.rs"]
#[allow(
    dead_code,
    reason = "this suite uses only the shared ETXTBSY retry, wait_for_stub, from the support module"
)]
mod support;
use support::wait_for_stub;

#[path = "support/carry_local.rs"]
#[allow(
    dead_code,
    reason = "this suite uses the granted device of the carry fixture and not its claim helpers"
)]
mod carry_local;
use carry_local::{Local, EXEC_ROOT, MATTHEW, MISS_REF};

const MEASURE: &str = "measure-build-forecast";
/// The measurement whose feature needs the carrier's running household.
const HOUSEHOLD_MEASURE: &str = "measure-household-peers";
const HANDLE: &str = "matthew";
/// What `epr peer verdicts --json` prints for one carried green and for the same row naming another
/// grant or claim, with this run's own identities replaced by fixed names ([`Carrier::named`]).
/// `genesis/agentic/compute/measure-carry.test.mjs` judges these same rows, so a change of the
/// printed row fails here and a reader that no longer fits it fails there.
const VERDICT_ROWS: &str = include_str!("fixtures/measure-verdict-rows.json");
const BUILT_AT: &str = "2026-12-23T18:00:01.454480670+00:00";

/// brit for this suite: `covenant` goes to the carry fixture's stand-in; the build note and the
/// signed derivation note are files the test wrote; every signed body is kept for the test.
const BRIT: &str = r#"#!/usr/bin/env python3
import json, os, shutil, sys

here = os.path.dirname(os.path.realpath(__file__))
at = lambda name: os.path.join(here, name)
args = sys.argv[1:]
if args == ["--version"]:
    print("brit-build-ref stand-in")
    sys.exit(0)
rest = args[2:] if args[:1] == ["--repo"] else args
agent = open(at("agent")).read() if os.path.exists(at("agent")) else ""
os.environ["COVENANT_STUB_AGENT_ID"] = agent
if rest[0] == "covenant":
    os.execv(at("brit-covenant"), [at("brit-covenant"), *args])
if rest == ["signer", "--json"]:
    print(json.dumps({"agentId": agent}))
elif rest[:2] == ["build", "get"]:
    print(open(at("build.json")).read())
elif rest[:2] == ["derivation", "put"]:
    shutil.copy(rest[rest.index("--body-file") + 1], at("signed-body"))
    open(at("locator"), "w").write(rest[rest.index("--key") + 1])
    print(json.load(open(at("note.json")))["cid"] if os.path.exists(at("note.json")) else "unsigned")
elif rest[:2] == ["derivation", "show"]:
    print(open(at("note.json")).read())
else:
    sys.exit(2)
"#;

fn git(root: &Path, args: &[&str], input: &[u8]) -> String {
    let mut child = elohim_epr_cli::process::build_command("git", args, root, &[])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "git {args:?} failed");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A second device of the same steward, with its own checkout.
struct Sibling {
    dir: TempDir,
    checkout: TempDir,
    key: DeviceKey,
}

impl Sibling {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let checkout = TempDir::new().unwrap();
        carry_local::write(
            checkout.path(),
            ".epr-meta/repository.yaml",
            "version: 1\nagent: repo:ethosengine/elohim\n",
        );
        let key = DeviceKey::load_or_generate(&dir.path().join("ed25519.seed")).unwrap();
        Self { dir, checkout, key }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .env(DEVICE_KEY_ENV, self.dir.path().join("ed25519.seed"))
            .env("XDG_CONFIG_HOME", self.dir.path().join("config"))
            .env("XDG_CACHE_HOME", self.dir.path().join("cache"))
            .env("EPR_STORE", self.dir.path().join("epr-store"))
            .env("EPR_PAYLOAD_STORE", self.dir.path().join("payload"))
            .env_remove("BRIT_BUILD_REF_BIN")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID")
            .current_dir(self.checkout.path());
        command
    }
}

fn node_id(command: &mut Command) -> String {
    let out = command.args(["peer", "id"]).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A carrier under a grant for one measurement alone, and the sibling whose miss it claims.
struct Carrier {
    project: &'static str,
    f: Local,
    sibling: Sibling,
    grant: String,
    carry: String,
    commit: String,
    closure: String,
    /// The view the run's receipt names; a new measurement must name one.
    view: Option<String>,
    /// The household the run's receipt names, as the launcher measured it.
    household: Option<Value>,
}

/// A device whose brit signs with its device key.
fn signing_host() -> Local {
    let f = Local::new();
    let tools = f.tools.path();
    let brit = tools.join("brit-build-ref");
    std::fs::rename(&brit, tools.join("brit-covenant")).unwrap();
    std::fs::write(&brit, BRIT).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&brit, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    wait_for_stub(&brit);
    std::fs::write(tools.join("agent"), agent(&f).1).unwrap();
    f
}

/// [`signing_host`], holding a grant for `project` until `until`.
fn granted(project: &str, until: DateTime<Utc>) -> (Local, String) {
    let f = signing_host();
    let (_, grant) = f.grant_unbound_for(project, until);
    f.bind_envelope();
    f.stand(MATTHEW);
    (f, grant)
}

/// The key this device's brit signs with, and its name in hex.
fn agent(f: &Local) -> (DeviceKey, String) {
    let key = DeviceKey::load(&f.key_file).unwrap();
    let agent = key
        .public_key_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    (key, agent)
}

impl Carrier {
    fn new() -> Self {
        Self::of(MEASURE)
    }

    fn of(project: &'static str) -> Self {
        let (f, grant) = granted(project, Utc::now() + TimeDelta::hours(1));
        let sibling = Sibling::new();
        let own = DeviceKey::load(&f.key_file).unwrap();
        let request = device_enroll(f.root(), HANDLE, &sibling.key).unwrap();
        let authorization =
            device_authorize(f.root(), &serde_json::to_string(&request).unwrap(), &own).unwrap();
        device_bind(
            f.root(),
            &serde_json::to_string(&authorization).unwrap(),
            &sibling.key,
        )
        .unwrap();
        let theirs = node_id(&mut sibling.command());
        device_endpoint(f.root(), None, &theirs, &sibling.key).unwrap();
        device_endpoint(f.root(), None, &node_id(&mut f.command(&[])), &own).unwrap();

        let commit = git(f.root(), &["rev-parse", "HEAD"], b"");
        let mut carrier = Self {
            project,
            f,
            sibling,
            grant,
            carry: String::new(),
            commit,
            closure: "ab".repeat(32),
            view: Some("0f".repeat(32)),
            household: None,
        };
        carrier.claim_ask('0');
        carrier
    }

    /// The sibling asks for the measurement, on its own intent and change, and this carrier claims
    /// that ask.
    fn claim_ask(&mut self, digit: char) {
        let intent = atom_cid(&format!("a measurement's landing {digit}")).unwrap();
        let change = format!("I{}", digit.to_string().repeat(40));
        let miss = self.f.append(carry_local::event(
            intent,
            vec![
                "dev-landing:misses".into(),
                change.clone(),
                "reason:misses".into(),
                "measure:dev-landing@1".into(),
                "value:1".into(),
                format!("env:change={change}"),
                format!("env:commit={}", self.commit),
                format!("env:ref={MISS_REF}"),
                format!("env:miss={}={}", self.project, self.closure),
                format!("via:{}", self.sibling.key.did_key()),
            ],
        ));
        let claim = self.f.ok(&[
            "flow",
            "intend",
            "--carry",
            &intent.to_string(),
            "--project",
            self.project,
            "--closure",
            &self.closure,
            "--miss",
            &miss.to_string(),
            "--valid-for",
            "600",
            "--grant",
            &self.grant,
            "--exec-root",
            EXEC_ROOT,
            "--json",
            "--root",
            &self.f.root_text(),
        ]);
        self.carry = claim["commitment"].as_str().unwrap().to_string();
    }

    fn tool(&self, name: &str) -> PathBuf {
        self.f.tools.path().join(name)
    }

    /// Hand `gate-produce` the receipt of a run with this exit status and scenario count, after
    /// writing the build note brit would hold for it.
    fn produce(&self, exit: i32, scenarios: u64) -> Output {
        let mut verdict = json!({
            "exit": exit,
            "corpus": {
                "driver": "cd".repeat(32), "targets": {"scenarios": scenarios},
                "carry": self.carry, "grant": self.grant,
                "commit": self.commit, "closure": self.closure,
            },
        });
        if let Some(view) = &self.view {
            verdict["corpus"]["view"] = json!(view);
        }
        if let Some(household) = &self.household {
            verdict["corpus"]["household"] = household.clone();
        }
        let step = format!("gate:{}", self.project);
        let (output, _) =
            BlobCid::encode_manifest(&json!({"stepName": step, "verdict": verdict})).unwrap();
        let attestation = BlobCid::compute(b"the gate's build note");
        let note = json!({
            "cid": attestation, "stepName": step, "outputCid": output.as_cid().to_bytes(),
            "success": exit == 0, "inputsHash": self.closure, "agentId": agent(&self.f).1,
            "builtAt": BUILT_AT, "buildDurationMs": 1500, "epoch": 3, "commit": self.commit,
        });
        std::fs::write(self.tool("build.json"), note.to_string()).unwrap();
        let receipt = json!({
            "project": self.project, "commit": self.commit, "closure": self.closure,
            "attestationId": attestation, "verdict": verdict,
        });
        let mut child = self
            .f
            .command(&["flow", "gate-produce", "--root", &self.f.root_text()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(receipt.to_string().as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    /// Sign the body `gate-produce` handed to brit, and store the note where brit keeps it.
    fn sign(&self) -> DerivationRecord {
        let body = std::fs::read(self.tool("signed-body")).unwrap();
        let locator = std::fs::read_to_string(self.tool("locator")).unwrap();
        let (key, agent) = agent(&self.f);
        let multikey = Multikey::ed25519(&key.public_key_bytes());
        let transcript =
            signing_transcript(b"brit:derivation@2:", 2, 0, multikey.as_bytes(), &body).unwrap();
        let note = encode_note(multikey.as_bytes(), &key.sign(&transcript), &body);
        let cid = BlobCid::compute(&note).to_string();
        let blob = git(self.f.root(), &["hash-object", "-w", "--stdin"], &note);
        let tree = git(
            self.f.root(),
            &["mktree"],
            format!("100644 blob {blob}\t{cid}\n").as_bytes(),
        );
        let tree = git(
            self.f.root(),
            &["mktree"],
            format!("040000 tree {tree}\t{locator}\n").as_bytes(),
        );
        let notes = format!(
            "refs/notes/brit/devices/{}/derivation",
            self.f.did.replace(':', "%3A")
        );
        git(self.f.root(), &["update-ref", &notes, &tree], b"");
        let body_hex: String = body.iter().map(|byte| format!("{byte:02x}")).collect();
        let shown = json!({"cid": cid, "signerKey": format!("ed01{agent}"), "bodyHex": body_hex});
        std::fs::write(self.tool("note.json"), shown.to_string()).unwrap();
        let witness = Witness::Attestation {
            epr: EprRef::new("fixture"),
        };
        DerivationRecord::decode_known_epoch(&body, witness)
            .unwrap()
            .into_parts()
            .0
    }

    fn produced(&self) -> Vec<FlowEvent> {
        self.f
            .records()
            .into_iter()
            .filter_map(|(_, record)| match record {
                FlowRecord::Event(event) if event.action == ReaVerb::Produce => Some(event),
                _ => None,
            })
            .collect()
    }

    /// `row` with everything that differs between two runs of this suite replaced by a fixed name,
    /// and without the CPU classes of the machine it runs on.
    fn named(&self, row: &Value, event: &FlowEvent, other: &str) -> Value {
        let mut text = row.to_string();
        for (found, name) in [
            (self.f.did.as_str(), "did:key:zCarrier"),
            (&agent(&self.f).1, &"a1".repeat(32)),
            (&self.grant, "the-grant"),
            (&self.carry, "the-carry"),
            (other, "another"),
            (&self.commit, &"c0".repeat(20)),
            (slot(event, "attestationId"), "the-attestation"),
            (&event.occurred_at, "2026-12-23T17:00:00Z"),
        ] {
            text = text.replace(found, name);
        }
        let mut named: Value = serde_json::from_str(&text).unwrap();
        for class in ["hostClass", "consumerClass"] {
            named.as_object_mut().unwrap().remove(class);
        }
        named
    }

    /// Nothing was signed and no Produce was written.
    fn wrote_nothing(&self) -> bool {
        !self.tool("signed-body").exists() && self.produced().is_empty()
    }

    /// This carrier's grant, as a `Cite` that covers the gate `eprfs` on `self/*` now.
    fn gate_grant(&self) -> FlowEvent {
        let at = |hours: i64| (Utc::now() + TimeDelta::hours(hours)).to_rfc3339();
        carry_local::event(
            self.grant.parse().unwrap(),
            vec![
                "dev-landing:grant".into(),
                "reason:grant".into(),
                "measure:dev-landing@1".into(),
                format!("env:grant={}", self.grant),
                format!("env:runner={}", self.f.did),
                "env:project=eprfs".into(),
                "env:ref=self/*".into(),
                format!("env:valid_from={}", at(-1)),
                format!("env:valid_until={}", at(1)),
                format!("env:words={}", self.grant),
            ],
        )
    }

    /// The sibling's head table says it has folded all this carrier announced, and its policy says
    /// when a device is silent.
    fn sibling_hears_all(&self) {
        let root = self.sibling.checkout.path().canonicalize().unwrap();
        carry_local::write(
            &root,
            "genesis/agentic/pool-policy.json",
            r#"{"berth":{"channel":{"freshness_s":90}}}"#,
        );
        let mut table = eprfs_peer::HeadTable {
            store: Some(eprfs_peer::StorePlace {
                log: root.join(".eprfs/status/flows.jsonl"),
                root,
            }),
            ..eprfs_peer::HeadTable::default()
        };
        table.devices.insert(
            self.f.did.clone(),
            eprfs_peer::DeviceHead {
                seq: 7,
                root: BlobCid::compute(b"the carrier's channel root"),
                at: 1,
                highest_at: None,
                folded: std::collections::BTreeMap::new(),
                // Just now: a signer that is silent is refused before its verdict is read.
                folded_at: u64::try_from(Utc::now().timestamp_millis()).unwrap(),
                events_folded: 1,
                nack: eprfs_peer::NackLeaf::default(),
                // Holds against any log: no event of the signer's lies before its first byte.
                coverage: Some(eprfs_peer::FoldCoverage {
                    events: 0,
                    log_offset: 0,
                }),
            },
        );
        table.channel.advertised.insert(self.f.did.clone(), 7);
        table.channel.unsettled = Some(Default::default());
        table
            .save(&self.sibling.dir.path().join("config/epr/peer"))
            .unwrap();
    }

    /// `epr peer verdicts --json` on the sibling, over exactly `events` folded from this carrier.
    fn read_by_sibling(&self, events: &[FlowEvent]) -> Value {
        let root = self.sibling.checkout.path();
        let roster = format!(".eprfs/status/participants/{HANDLE}.jsonl");
        let text = std::fs::read_to_string(self.f.root().join(&roster)).unwrap();
        carry_local::write(root, &roster, &text);
        let log = root.join(".eprfs/status/flows.jsonl");
        if log.exists() {
            std::fs::remove_file(&log).unwrap();
        }
        let mut store = SidecarFlowStore::open(root).unwrap();
        for event in events {
            let mut folded = event.clone();
            folded.classified_as.push(format!("via:{}", self.f.did));
            store.append(FlowRecord::Event(folded)).unwrap();
        }
        let out = self
            .sibling
            .command()
            .args(["peer", "verdicts", "--project", self.project, "--closure"])
            .args([&self.closure, "--json", "--root"])
            .arg(root)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{stderr}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

/// The stored note in canonical DAG-CBOR: `{key, sig, body, epoch: 2, scheme: 0}`.
fn encode_note(key: &[u8], sig: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = vec![0xa5];
    for (name, bytes) in [("key", key), ("sig", sig), ("body", body)] {
        out.push(0x60 + u8::try_from(name.len()).unwrap());
        out.extend(name.as_bytes());
        match u8::try_from(bytes.len()) {
            Ok(len) => out.extend([0x58, len]),
            Err(_) => {
                out.push(0x59);
                out.extend(u16::try_from(bytes.len()).unwrap().to_be_bytes());
            }
        }
        out.extend(bytes);
    }
    out.extend(b"\x65epoch\x02\x66scheme\x00");
    out
}

fn slot<'a>(event: &'a FlowEvent, name: &str) -> &'a str {
    let prefix = format!("env:{name}=");
    event
        .classified_as
        .iter()
        .find_map(|slot| slot.strip_prefix(prefix.as_str()))
        .unwrap()
}

fn restated(event: &FlowEvent, name: &str, value: &str) -> FlowEvent {
    let prefix = format!("env:{name}=");
    let mut event = event.clone();
    let slot = event
        .classified_as
        .iter_mut()
        .find(|slot| slot.starts_with(&prefix))
        .unwrap();
    *slot = format!("{prefix}{value}");
    event
}

/// A void of `grant`, as a verifier records one on this device.
fn void(f: &Local, grant: &str) {
    f.append(carry_local::event(
        grant.parse().unwrap(),
        vec![
            "dev-landing:grant".into(),
            "reason:grant".into(),
            "measure:dev-landing@1".into(),
            "env:void=validUntil matches".into(),
            "env:voided_by=verifier-session".into(),
            format!("env:runner={}", f.did),
        ],
    ));
}

#[test]
fn a_carried_green_is_signed_under_its_grant_and_no_reader_reuses_it() {
    let carrier = Carrier::new();
    let view = carrier.view.clone().unwrap();
    // brit has not signed yet, so the first call stops after handing over the body.
    let unsigned = carrier.produce(0, 1);
    assert!(!unsigned.status.success());
    let stderr = String::from_utf8_lossy(&unsigned.stderr);
    assert!(carrier.tool("signed-body").exists(), "{stderr}");
    assert!(carrier.produced().is_empty());
    let record = carrier.sign();
    assert_eq!(
        record.basis,
        DerivationBasis::UnderGrant {
            grant: carrier.grant.clone()
        }
    );

    let out = carrier.produce(0, 1);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let produced = carrier.produced();
    let [event] = produced.as_slice() else {
        panic!("one Produce, not {}", produced.len());
    };
    assert_eq!(slot(event, "project"), MEASURE);
    assert_eq!(slot(event, "success"), "true");
    assert_eq!(slot(event, "grant"), carrier.grant);
    assert_eq!(slot(event, "carry"), carrier.carry);
    // The time the carrier's own record states, in whole seconds.
    assert_eq!(slot(event, "observedAt"), "2026-12-23T18:00:01Z");
    let result: Value =
        serde_json::from_slice(&STANDARD.decode(slot(event, "resultBytes")).unwrap()).unwrap();
    assert_eq!(result["targets"], json!({"scenarios": 1}));
    assert_eq!(result["view"], view);

    // The sibling sees whose grant and signature it is, and no reusable derivation.
    let rows = carrier.read_by_sibling(std::slice::from_ref(event));
    let row = &rows[0];
    assert_eq!(
        row["underGrant"],
        json!({
            "grant": carrier.grant,
            "signer": format!("ed01{}", agent(&carrier.f).1),
            "signerBinding": "device-key",
            "carry": carrier.carry,
            "view": view,
        }),
        "{row:#}"
    );
    assert_eq!(row.get("underGrantRefused"), None, "{row:#}");
    assert_eq!(row.get("derivation"), None, "{row:#}");
    let refused = row["derivationRefused"].as_str().unwrap();
    assert!(refused.starts_with("basis-not-computed"), "{refused}");

    // `gate-use` draws nothing on it.
    let root = carrier.sibling.checkout.path();
    let request = json!({
        "produce": event_cid(event), "project": MEASURE, "closure": carrier.closure,
        "commit": carrier.commit,
    });
    let before = std::fs::read(root.join(".eprfs/status/flows.jsonl")).unwrap();
    let mut child = carrier
        .sibling
        .command()
        .args(["flow", "gate-use", "--root"])
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("no-verified-produce"), "{stderr}");
    assert!(stderr.contains("basis-not-computed"), "{stderr}");
    let after = std::fs::read(root.join(".eprfs/status/flows.jsonl")).unwrap();
    assert_eq!(before, after, "a refused draw writes nothing");

    // Renamed to a gate, it admits no ref update for that gate.
    let gate = restated(event, "project", "eprfs");
    carrier.read_by_sibling(&[gate, carrier.gate_grant()]);
    carrier.sibling_hears_all();
    let out = carrier
        .sibling
        .command()
        .args(["flow", "carry", "admit-update", "--project", "eprfs"])
        .args(["--device", &carrier.f.did, "--grant", &carrier.grant])
        .args(["--closure", &carrier.closure, "--commit", &carrier.commit])
        .args(["--ref", MISS_REF, "--json", "--root"])
        .arg(root)
        .output()
        .unwrap();
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["reason"], "candidate-verdict-refused", "{answer:#}");

    // Another grant or claim on the row is not the one that was signed.
    let other = atom_cid(&"another grant".to_string()).unwrap().to_string();
    let mut printed = json!({"green": carrier.named(row, event, &other)});
    for (name, key) in [("grant", "otherGrant"), ("carry", "otherCarry")] {
        let rows = carrier.read_by_sibling(&[restated(event, name, &other)]);
        let row = &rows[0];
        assert_eq!(row.get("underGrant"), None, "{name}: {row:#}");
        let refused = row["underGrantRefused"].as_str().unwrap();
        assert!(refused.contains(name), "{refused}");
        printed[key] = carrier.named(row, event, &other);
    }
    let pinned: Value = serde_json::from_str(VERDICT_ROWS).unwrap();
    assert_eq!(
        printed, pinned,
        "the printed rows moved; they are now\n{printed:#}"
    );
}

fn event_cid(event: &FlowEvent) -> String {
    let cid: Cid = FlowRecord::Event(event.clone()).cid().unwrap();
    cid.to_string()
}

/// `check_publication` refuses a claim whose ask is closed, so each publication here shows that the
/// ask was still open beside the older results for the same commit and closure.
#[test]
fn the_same_commit_is_claimed_and_published_again_after_a_carried_green() {
    let mut carrier = Carrier::new();
    for (digit, published) in [('1', 1), ('2', 2)] {
        carrier.produce(0, 1);
        carrier.sign();
        let out = carrier.produce(0, 1);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{stderr}");
        assert_eq!(carrier.produced().len(), published);
        carrier.claim_ask(digit);
    }
}

#[test]
fn a_red_or_empty_run_or_a_missing_or_malformed_view_signs_nothing_and_writes_nothing() {
    let mut carrier = Carrier::new();
    for (exit, scenarios) in [(1, 1), (0, 0)] {
        let out = carrier.produce(exit, scenarios);
        assert!(!out.status.success(), "exit {exit}, {scenarios} scenarios");
        assert!(
            carrier.wrote_nothing(),
            "exit {exit}, {scenarios} scenarios"
        );
    }
    let named = carrier.view.take();
    for (view, why) in [
        (
            None,
            "a new measure-build-forecast receipt must name its view",
        ),
        (
            Some("not a digest".into()),
            "invalid measure-build-forecast view",
        ),
    ] {
        carrier.view = view;
        let out = carrier.produce(0, 1);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(stderr.contains(why), "{stderr}");
        assert!(carrier.wrote_nothing());
    }
    // The fixture is otherwise whole: the same run, green and naming its view, reaches the signer.
    carrier.view = named;
    carrier.produce(0, 1);
    assert!(carrier.tool("signed-body").exists());
}

/// The names and transport ids a launcher measured, in the shape its receipt carries them.
fn household() -> Value {
    json!({"peers": {
        "james": "12D3KooWAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "jessica": "12D3KooWBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
    }})
}

#[test]
fn a_household_measurement_is_signed_with_its_household_and_a_sibling_reads_the_name() {
    let mut carrier = Carrier::of(HOUSEHOLD_MEASURE);
    // A receipt that names none, or a malformed one, signs nothing.
    let mut with_url = household();
    with_url["peers"]["james"] = "http://localhost:8092".into();
    for wrong in [None, Some(json!({"peers": {}})), Some(with_url)] {
        carrier.household = wrong;
        let out = carrier.produce(0, 1);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(
            stderr.contains("invalid measure-household-peers household"),
            "{stderr}"
        );
        assert!(carrier.wrote_nothing());
    }
    carrier.household = Some(household());
    carrier.produce(0, 1);
    carrier.sign();
    let out = carrier.produce(0, 1);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let produced = carrier.produced();
    let [event] = produced.as_slice() else {
        panic!("one Produce, not {}", produced.len());
    };
    let result: Value =
        serde_json::from_slice(&STANDARD.decode(slot(event, "resultBytes")).unwrap()).unwrap();
    assert_eq!(result["household"], household());
    let rows = carrier.read_by_sibling(std::slice::from_ref(event));
    assert_eq!(rows[0]["underGrant"]["household"], household(), "{rows:#}");
    assert_eq!(rows[0].get("derivation"), None, "{rows:#}");
}

#[test]
fn a_household_named_by_another_measurement_is_not_signed() {
    let mut carrier = Carrier::new();
    carrier.household = Some(household());
    carrier.produce(0, 1);
    carrier.sign();
    let out = carrier.produce(0, 1);
    assert!(out.status.success());
    let produced = carrier.produced();
    let result: Value =
        serde_json::from_slice(&STANDARD.decode(slot(&produced[0], "resultBytes")).unwrap())
            .unwrap();
    assert_eq!(result.get("household"), None);
}

#[test]
fn a_voided_or_expired_grant_signs_nothing() {
    let carrier = Carrier::new();
    void(&carrier.f, &carrier.grant);
    let out = carrier.produce(0, 1);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("void"), "{stderr}");
    assert!(carrier.wrote_nothing());

    // A grant that has ended is refused by its own end, before any claim is read.
    let mut carrier = Carrier::new();
    let f = signing_host();
    let (until, _, grant) = f.grant_soon_over(MEASURE);
    Local::wait_past(until);
    carrier.commit = git(f.root(), &["rev-parse", "HEAD"], b"");
    carrier.grant = grant;
    carrier.f = f;
    let out = carrier.produce(0, 1);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("expired"), "{stderr}");
    assert!(carrier.wrote_nothing());
}
