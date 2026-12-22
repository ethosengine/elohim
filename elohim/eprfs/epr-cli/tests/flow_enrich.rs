//! `epr flow enrich`: immutable target, closed kind vocabulary, tuple idempotence and derived
//! verdict fields through the binary surface.
#![cfg(feature = "peer")]

use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Output};

use elohim_epr_cli::{
    device_key::DeviceKey,
    flow::{
        enrich::{enrichment_signing_message, read_enrichments, SignatureStanding},
        misses::open_misses,
    },
};
use elohim_epr_rea::{
    atom_cid, record_signing_message, ActorRecord, ActorStore, ActorWitness, AgentRef, FlowEvent,
    FlowRecord, FlowStore, Magnitude, ParticipantRow, ReaVerb, RecordSignature, SidecarActorStore,
    SidecarFlowStore, SidecarRoster,
};
use tempfile::TempDir;

const PROJECT: &str = "eprfs";
const CLOSURE: &str = "closure-a";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

struct Fixture {
    root: TempDir,
    keys: TempDir,
    did: String,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join(".epr-meta")).unwrap();
        std::fs::create_dir_all(root.path().join(".claude/epr-meta")).unwrap();
        std::fs::write(
            root.path().join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:test/enrichment\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join(".claude/epr-meta/measures.yaml"),
            "measures:\n  - id: attestation-enrichment\n    version: 1\n    family: gate\n    unit: enrichments\n",
        )
        .unwrap();
        std::fs::write(root.path().join("README.md"), "fixture\n").unwrap();
        git(root.path(), &["init", "-q"]);
        git(root.path(), &["config", "user.name", "Enrichment Test"]);
        git(
            root.path(),
            &["config", "user.email", "enrichment@example.test"],
        );
        git(root.path(), &["add", "."]);
        git(root.path(), &["commit", "-q", "-m", "fixture"]);

        let keys = tempfile::tempdir().unwrap();
        let key_file = keys.path().join("elohim/device/ed25519.seed");
        let key = DeviceKey::load_or_generate(&key_file).unwrap();
        let did = key.did_key();
        Self { root, keys, did }
    }

    fn records(&self) -> Vec<(cid::Cid, FlowRecord)> {
        SidecarFlowStore::open(self.root.path())
            .unwrap()
            .records()
            .unwrap()
    }

    fn append(&self, record: FlowRecord) -> cid::Cid {
        SidecarFlowStore::open(self.root.path())
            .unwrap()
            .append(record)
            .unwrap()
    }

    fn verdict(&self) -> cid::Cid {
        self.append(gate_verdict(PROJECT, CLOSURE, COMMIT, true, None))
    }

    fn enrich(&self, verdict: &str, outcome: &str, extra: &[&str]) -> Output {
        self.enrich_with(&["--verdict", verdict, "--outcome", outcome], extra)
    }

    fn enrich_selector(&self, project: &str, closure: &str, from_device: Option<&str>) -> Output {
        let mut selector = vec!["--project", project, "--closure", closure];
        if let Some(device) = from_device {
            selector.extend(["--from-device", device]);
        }
        self.enrich_with(&selector, &["--outcome", "green"])
    }

    fn resolve_selector(&self, project: &str, closure: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_epr"))
            .args([
                "flow",
                "enrich",
                "--root",
                self.root.path().to_str().unwrap(),
                "--project",
                project,
                "--closure",
                closure,
                "--resolve-only",
                "--json",
            ])
            .env("XDG_CONFIG_HOME", self.keys.path())
            .env("XDG_CACHE_HOME", self.keys.path().join("cache-home"))
            .env_remove("ELOHIM_DEVICE_KEY_FILE")
            .output()
            .unwrap()
    }

    fn enrich_with(&self, target: &[&str], extra: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .args([
                "flow",
                "enrich",
                "--root",
                self.root.path().to_str().unwrap(),
                "--json",
                "--kind",
                "re-executed",
                "--method",
                "gate-v3/judge-v1",
            ])
            .args(target)
            .args(extra)
            .env("XDG_CONFIG_HOME", self.keys.path())
            .env("XDG_CACHE_HOME", self.keys.path().join("cache-home"))
            .env_remove("ELOHIM_DEVICE_KEY_FILE")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID");
        command.output().unwrap()
    }

    /// `epr flow enrich --verify --json`: the reader's exit and its JSON.
    fn verify(&self) -> (bool, serde_json::Value) {
        let output = Command::new(env!("CARGO_BIN_EXE_epr"))
            .args(["flow", "enrich", "--verify", "--json", "--root"])
            .arg(self.root.path())
            .env("XDG_CONFIG_HOME", self.keys.path())
            .env("XDG_CACHE_HOME", self.keys.path().join("cache-home"))
            .env_remove("ELOHIM_DEVICE_KEY_FILE")
            .output()
            .unwrap();
        let json = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
        (output.status.success(), json)
    }

    /// The signed enrichment and its signature event, as `epr flow enrich` wrote them.
    fn signed_pair(&self) -> ((cid::Cid, FlowEvent), FlowEvent) {
        let verdict = self.verdict();
        success_json(self.enrich(&verdict.to_string(), "green", &["--seconds", "12"]));
        let records = self.records();
        let (cid, event) = enrichment_events(&records).pop().unwrap();
        let signature = signature_events(&records).pop().unwrap().clone();
        ((cid, event.clone()), signature)
    }

    /// Replace the log with one holding only `records`.
    fn rewrite(&self, records: Vec<FlowRecord>) {
        std::fs::remove_file(self.root.path().join(".eprfs/status/flows.jsonl")).unwrap();
        for record in records {
            self.append(record);
        }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.root.path().join(".eprfs/status/flows.jsonl")).unwrap()
    }
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn success_json(output: Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn gate_verdict(
    project: &str,
    closure: &str,
    commit: &str,
    success: bool,
    via: Option<&str>,
) -> FlowRecord {
    let mut event = FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("human:fixture".into()),
        receiver: AgentRef("repo:test/enrichment".into()),
        resource: atom_cid(&"gate-verdict-resource".to_string()).unwrap(),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "run-note".into(),
        },
        process: None,
        in_scope_of: atom_cid(&"scope".to_string()).unwrap(),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-11-25T00:00:00Z".into(),
        classified_as: vec![
            "run:observation".into(),
            ".".into(),
            "reason:verdict".into(),
            "measure:gate-verdict@1".into(),
            "value:1".into(),
            format!("env:project={project}"),
            format!("env:closure={closure}"),
            format!("env:commit={commit}"),
            format!("env:success={success}"),
            "env:seconds=12".into(),
        ],
    };
    if let Some(device) = via {
        event.classified_as.push(format!("via:{device}"));
    }
    FlowRecord::Event(event)
}

fn miss() -> FlowRecord {
    FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("human:fixture".into()),
        receiver: AgentRef("repo:test/enrichment".into()),
        resource: atom_cid(&"landing-intent".to_string()).unwrap(),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "landings".into(),
        },
        process: None,
        in_scope_of: atom_cid(&"scope".to_string()).unwrap(),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-11-25T00:00:00Z".into(),
        classified_as: vec![
            "dev-landing:misses".into(),
            "I0123456789abcdef0123456789abcdef01234567".into(),
            "reason:misses".into(),
            "measure:dev-landing@1".into(),
            "value:1".into(),
            "env:change=I0123456789abcdef0123456789abcdef01234567".into(),
            format!("env:commit={COMMIT}"),
            "env:ref=refs/heads/self/enrichment-test".into(),
            "env:miss=other-project=other-closure".into(),
        ],
    })
}

fn enrichment_events(records: &[(cid::Cid, FlowRecord)]) -> Vec<(cid::Cid, &FlowEvent)> {
    records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Event(event)
                if event
                    .classified_as
                    .iter()
                    .any(|slot| slot == "measure:attestation-enrichment@1") =>
            {
                Some((*cid, event))
            }
            _ => None,
        })
        .collect()
}

fn signature_events(records: &[(cid::Cid, FlowRecord)]) -> Vec<&FlowEvent> {
    records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event)
                if event.classified_as.first().map(String::as_str)
                    == Some("enrichment:signature") =>
            {
                Some(event)
            }
            _ => None,
        })
        .collect()
}

/// `signature` with its signer and signature slots replaced.
fn signature_by(signature: &FlowEvent, signer: &str, hex: &str) -> FlowRecord {
    let mut event = signature.clone();
    event.classified_as = vec![
        "enrichment:signature".into(),
        format!("signer:{signer}"),
        format!("signature:{hex}"),
    ];
    FlowRecord::Event(event)
}

fn env<'a>(event: &'a FlowEvent, name: &str) -> Option<&'a str> {
    let prefix = format!("env:{name}=");
    event
        .classified_as
        .iter()
        .find_map(|slot| slot.strip_prefix(&prefix))
}

fn signature_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn enrichment_appends_without_mutating_records_or_gate_decisions() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict();
    fixture.append(miss());
    let records_before = fixture.records();
    let cids_before: Vec<_> = records_before.iter().map(|(cid, _)| *cid).collect();
    let atoms_before: BTreeSet<_> = cids_before.iter().copied().collect();
    let misses_before = open_misses(&records_before, &|_| false, Some(&fixture.did));
    assert_eq!(misses_before.len(), 1);
    let bytes_before = fixture.log();

    let written = success_json(fixture.enrich(&verdict.to_string(), "green", &[]));
    assert_eq!(written["appended"], true);

    let bytes_after = fixture.log();
    assert!(bytes_after.starts_with(&bytes_before));
    let records_after = fixture.records();
    let preserved: BTreeSet<_> = records_after
        .iter()
        .map(|(cid, _)| *cid)
        .filter(|cid| atoms_before.contains(cid))
        .collect();
    assert_eq!(preserved, atoms_before);
    assert_eq!(
        records_after
            .iter()
            .take(cids_before.len())
            .map(|(cid, _)| *cid)
            .collect::<Vec<_>>(),
        cids_before
    );
    assert_eq!(
        open_misses(&records_after, &|_| false, Some(&fixture.did)),
        misses_before
    );
}

#[test]
fn identical_enrichment_is_idempotent() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict().to_string();
    let first = success_json(fixture.enrich(&verdict, "green", &["--seconds", "12"]));
    let count = fixture.records().len();
    let replay = success_json(fixture.enrich(&verdict, "green", &["--seconds", "99"]));
    assert_eq!(first["cid"], replay["cid"]);
    assert_eq!(replay["appended"], false);
    assert_eq!(fixture.records().len(), count);
    assert_eq!(enrichment_events(&fixture.records()).len(), 1);
}

#[test]
fn resolve_only_names_the_verdict_and_appends_nothing() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict();
    let bytes = fixture.log();

    let resolved = success_json(fixture.resolve_selector(PROJECT, CLOSURE));

    assert_eq!(resolved["verdict"], verdict.to_string());
    assert_eq!(resolved["project"], PROJECT);
    assert_eq!(resolved["closure"], CLOSURE);
    assert_eq!(resolved["commit"], COMMIT);
    assert_eq!(fixture.log(), bytes);
    assert!(enrichment_events(&fixture.records()).is_empty());
}

#[test]
fn not_comparable_requires_and_records_one_line_reason() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict().to_string();
    let count = fixture.records().len();

    let missing = fixture.enrich(&verdict, "not-comparable", &[]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr)
        .contains("--outcome not-comparable needs --reason <one-line reason>"));
    assert_eq!(fixture.records().len(), count);

    let written =
        success_json(fixture.enrich(&verdict, "not-comparable", &["--reason", "closure differs"]));
    assert_eq!(written["outcome"], "not-comparable");
    let records = fixture.records();
    let (_, event) = enrichment_events(&records).pop().unwrap();
    assert_eq!(env(event, "outcome"), Some("not-comparable"));
    assert_eq!(env(event, "reason"), Some("closure differs"));

    let misplaced = fixture.enrich(&verdict, "green", &["--reason", "not allowed"]);
    assert!(!misplaced.status.success());
    assert!(String::from_utf8_lossy(&misplaced.stderr)
        .contains("--reason is only valid with --outcome not-comparable"));
}

#[test]
fn disagreement_is_a_second_record_and_preserves_verdict() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict();
    let verdict_record = fixture
        .records()
        .into_iter()
        .find(|(cid, _)| cid == &verdict)
        .unwrap()
        .1;
    let green = success_json(fixture.enrich(&verdict.to_string(), "green", &[]));
    let red = success_json(fixture.enrich(&verdict.to_string(), "red", &[]));
    assert_ne!(green["cid"], red["cid"]);
    let records = fixture.records();
    assert_eq!(enrichment_events(&records).len(), 2);
    assert_eq!(
        records.iter().find(|(cid, _)| cid == &verdict).unwrap().1,
        verdict_record
    );
}

#[test]
fn reserved_unknown_kinds_and_unknown_verdict_append_nothing() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict().to_string();
    let count = fixture.records().len();
    for (kind, expected) in [
        (
            "household-witnessed",
            "kind household-witnessed is reserved, not implemented",
        ),
        ("accepted", "kind accepted is reserved, not implemented"),
        ("invented", "unknown kind `invented`"),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        let output = command
            .args([
                "flow",
                "enrich",
                "--root",
                fixture.root.path().to_str().unwrap(),
                "--verdict",
                &verdict,
                "--kind",
                kind,
                "--outcome",
                "green",
                "--method",
                "judge-v1",
            ])
            .env("XDG_CONFIG_HOME", fixture.keys.path())
            .env("XDG_CACHE_HOME", fixture.keys.path().join("cache-home"))
            .env_remove("ELOHIM_DEVICE_KEY_FILE")
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let unknown = atom_cid(&"unknown-verdict".to_string()).unwrap();
    let output = fixture.enrich(&unknown.to_string(), "green", &[]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no gate-verdict@1 with CID"));
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn enrichment_derives_project_closure_and_commit_from_verdict() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict();
    let run = atom_cid(&"reexecution-run".to_string()).unwrap();
    let forged = fixture.enrich(
        &verdict.to_string(),
        "green",
        &["--project", "forged-project"],
    );
    assert!(!forged.status.success());
    assert!(String::from_utf8_lossy(&forged.stderr)
        .contains("--verdict cannot be combined with --project, --closure, or --from-device"));

    let result = success_json(fixture.enrich(
        &verdict.to_string(),
        "green",
        &["--run", &run.to_string(), "--seconds", "19"],
    ));
    assert_eq!(result["project"], PROJECT);
    assert_eq!(result["closure"], CLOSURE);
    assert_eq!(result["device"], fixture.did);
    let records = fixture.records();
    let (_, event) = enrichment_events(&records).pop().unwrap();
    assert_eq!(event.resource, verdict);
    assert_eq!(event.provider.0, fixture.did);
    assert_eq!(env(event, "project"), Some(PROJECT));
    assert_eq!(env(event, "closure"), Some(CLOSURE));
    assert_eq!(env(event, "commit"), Some(COMMIT));
    assert_eq!(env(event, "verdict"), Some(verdict.to_string().as_str()));
    assert_eq!(env(event, "run"), Some(run.to_string().as_str()));
    assert_eq!(env(event, "seconds"), Some("19"));
}

#[test]
fn selector_resolves_own_newest_green_in_store_order() {
    let fixture = Fixture::new();
    let older = fixture.append(gate_verdict(
        PROJECT,
        CLOSURE,
        "1111111111111111111111111111111111111111",
        true,
        None,
    ));
    let newer = fixture.append(gate_verdict(
        PROJECT,
        CLOSURE,
        "2222222222222222222222222222222222222222",
        true,
        None,
    ));
    fixture.append(gate_verdict(
        PROJECT,
        CLOSURE,
        "3333333333333333333333333333333333333333",
        false,
        None,
    ));

    let result = success_json(fixture.enrich_selector(PROJECT, CLOSURE, None));
    assert_eq!(result["verdict"], newer.to_string());
    assert_ne!(result["verdict"], older.to_string());
    let records = fixture.records();
    let (_, event) = enrichment_events(&records).pop().unwrap();
    assert_eq!(event.resource, newer);
    assert_eq!(env(event, "verdict"), Some(newer.to_string().as_str()));
}

#[test]
fn selector_resolves_an_admitted_siblings_green_by_device() {
    let fixture = Fixture::new();
    let own_key = DeviceKey::load(&fixture.keys.path().join("elohim/device/ed25519.seed")).unwrap();
    let sibling_key =
        DeviceKey::load_or_generate(&fixture.keys.path().join("sibling.seed")).unwrap();
    let witness = ActorRecord::Witness(
        ActorWitness::new(
            "human:fixture",
            "agent:test@fixture-model",
            "flow-enrich-test",
            "operator present for the enrichment fixture",
            "2026-11-25T00:00:00Z",
        )
        .unwrap(),
    );
    let witness_cid = witness.cid().unwrap();
    let signed = ActorRecord::Signed(
        RecordSignature::new(
            &witness_cid,
            &own_key.did_key(),
            &own_key.sign(&record_signing_message(&witness_cid.to_string())),
        )
        .unwrap(),
    );
    let mut actor_store = SidecarActorStore::open(fixture.root.path()).unwrap();
    actor_store.append(witness).unwrap();
    actor_store.append(signed).unwrap();

    let own = own_key.did_key();
    let sibling = sibling_key.did_key();
    let mut genesis = ParticipantRow::Genesis {
        handle: "fixture".into(),
        chain_root: own.clone(),
        record_cid: witness_cid.to_string(),
        signer: own.clone(),
        signature: String::new(),
    };
    let genesis_signature = signature_hex(&own_key.sign(&genesis.signing_message().unwrap()));
    let ParticipantRow::Genesis { signature, .. } = &mut genesis else {
        unreachable!()
    };
    *signature = genesis_signature;
    let roster = SidecarRoster::open(fixture.root.path(), "fixture").unwrap();
    roster.append(genesis).unwrap();

    let mut binding = ParticipantRow::Binding {
        handle: "fixture".into(),
        chain_root: own.clone(),
        controller: sibling.clone(),
        authorized_by: own,
        sig_a: String::new(),
        sig_b: String::new(),
        nonce: "flow-enrich-sibling".into(),
    };
    let binding_message = binding.signing_message().unwrap();
    let sig_a = signature_hex(&own_key.sign(&binding_message));
    let sig_b = signature_hex(&sibling_key.sign(&binding_message));
    let ParticipantRow::Binding {
        sig_a: row_sig_a,
        sig_b: row_sig_b,
        ..
    } = &mut binding
    else {
        unreachable!()
    };
    *row_sig_a = sig_a;
    *row_sig_b = sig_b;
    roster.append(binding).unwrap();
    let verdict = fixture.append(gate_verdict(PROJECT, CLOSURE, COMMIT, true, Some(&sibling)));

    let result = success_json(fixture.enrich_selector(PROJECT, CLOSURE, Some(&sibling)));
    assert_eq!(result["verdict"], verdict.to_string());
    let records = fixture.records();
    let (_, event) = enrichment_events(&records).pop().unwrap();
    assert_eq!(event.resource, verdict);
    assert_eq!(env(event, "verdict"), Some(verdict.to_string().as_str()));
}

#[test]
fn selector_refuses_when_no_green_matches_and_appends_nothing() {
    let fixture = Fixture::new();
    fixture.append(gate_verdict(PROJECT, CLOSURE, COMMIT, false, None));
    let count = fixture.records().len();

    let output = fixture.enrich_selector(PROJECT, CLOSURE, None);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains(&format!(
        "no green gate-verdict@1 for {PROJECT} {CLOSURE} from {} in this device's fold",
        fixture.did
    )));
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn verdict_and_project_selector_are_mutually_exclusive() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict();
    let count = fixture.records().len();

    let output = fixture.enrich(
        &verdict.to_string(),
        "green",
        &["--project", PROJECT, "--closure", CLOSURE],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("--verdict cannot be combined with --project, --closure, or --from-device"));
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn a_new_enrichment_is_signed_by_a_second_record_naming_its_cid() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict();
    let written = success_json(fixture.enrich(&verdict.to_string(), "green", &[]));
    assert_eq!(written["signature"]["standing"], "signed");
    assert_eq!(written["signature"]["signer"], fixture.did);

    let records = fixture.records();
    let (cid, event) = enrichment_events(&records).pop().unwrap();
    assert_eq!(written["cid"], cid.to_string());
    assert!(
        !event
            .classified_as
            .iter()
            .any(|slot| slot.contains("signature")),
        "the signature is never a field of the record it signs"
    );
    let signatures = signature_events(&records);
    assert_eq!(signatures.len(), 1);
    assert_eq!(signatures[0].resource, cid);
    assert!(
        !signatures[0]
            .classified_as
            .iter()
            .any(|slot| slot.starts_with("measure:")),
        "no measure, so the default-deny crossing allow-list never admits it"
    );
    let key = DeviceKey::load(&fixture.keys.path().join("elohim/device/ed25519.seed")).unwrap();
    let expected = signature_hex(&key.sign(&enrichment_signing_message(&cid)));
    assert!(signatures[0]
        .classified_as
        .contains(&format!("signature:{expected}")));

    let (clean, read) = fixture.verify();
    assert!(clean);
    assert_eq!(read["enrichments"][0]["cid"], cid.to_string());
    assert_eq!(read["enrichments"][0]["signature"]["standing"], "signed");
    assert_eq!(read["orphaned"], serde_json::json!([]));

    // A replay appends neither record again.
    let count = records.len();
    let replay = success_json(fixture.enrich(&verdict.to_string(), "green", &[]));
    assert_eq!(replay["appended"], false);
    assert_eq!(replay["signature"]["standing"], "signed");
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn a_tampered_enrichment_does_not_inherit_the_signature() {
    let fixture = Fixture::new();
    let ((cid, event), signature) = fixture.signed_pair();
    let mut tampered = event;
    for slot in &mut tampered.classified_as {
        if slot == "env:outcome=green" {
            *slot = "env:outcome=red".into();
        }
    }

    // The same line edited in place: the store's own CID check refuses the whole read.
    let log = fixture.root.path().join(".eprfs/status/flows.jsonl");
    let edited = fixture
        .log()
        .replace("env:outcome=green", "env:outcome=red");
    std::fs::write(&log, edited).unwrap();
    assert!(read_enrichments(fixture.root.path()).is_err());

    // Re-addressed under its own CID: it reads unsigned, and the signature names nothing held.
    fixture.rewrite(vec![
        FlowRecord::Event(tampered.clone()),
        FlowRecord::Event(signature.clone()),
    ]);
    let read = read_enrichments(fixture.root.path()).unwrap();
    assert_eq!(read.enrichments.len(), 1);
    assert_eq!(read.enrichments[0].signature, SignatureStanding::Unsigned);
    assert_eq!(read.orphaned, vec![cid.to_string()]);
    assert!(!fixture.verify().0, "an orphaned signature is not clean");

    // The signature pointed at the tampered record: the signed bytes name the original CID.
    let mut moved = signature;
    let tampered = FlowRecord::Event(tampered);
    moved.resource = tampered.cid().unwrap();
    fixture.rewrite(vec![tampered, FlowRecord::Event(moved)]);
    let (clean, read) = fixture.verify();
    assert!(!clean);
    assert_eq!(read["enrichments"][0]["signature"]["standing"], "invalid");
}

#[test]
fn a_signature_by_another_device_is_invalid_and_never_voids_the_named_devices_own() {
    let fixture = Fixture::new();
    let ((cid, event), signature) = fixture.signed_pair();
    let other = DeviceKey::load_or_generate(&fixture.keys.path().join("other.seed")).unwrap();
    let message = enrichment_signing_message(&cid);
    let by_other = signature_hex(&other.sign(&message));

    // Valid under the other key, which the record does not name.
    let wrong = signature_by(&signature, &other.did_key(), &by_other);
    // The other key's bytes under the named device's DID.
    let forged = signature_by(&signature, &fixture.did, &by_other);
    for bad in [&wrong, &forged] {
        fixture.rewrite(vec![FlowRecord::Event(event.clone()), bad.clone()]);
        let read = read_enrichments(fixture.root.path()).unwrap();
        assert!(
            matches!(
                read.enrichments[0].signature,
                SignatureStanding::Invalid { .. }
            ),
            "{:?}",
            read.enrichments[0].signature
        );
        assert!(!fixture.verify().0);
    }

    // Beside the genuine one, in either order, a bad signature takes nothing away.
    for order in [
        vec![wrong.clone(), FlowRecord::Event(signature.clone())],
        vec![FlowRecord::Event(signature.clone()), forged.clone()],
    ] {
        let mut records = vec![FlowRecord::Event(event.clone())];
        records.extend(order);
        fixture.rewrite(records);
        let read = read_enrichments(fixture.root.path()).unwrap();
        assert_eq!(
            read.enrichments[0].signature,
            SignatureStanding::Signed {
                signer: fixture.did.clone()
            }
        );
    }
}

#[test]
fn an_actor_record_signature_over_the_same_cid_is_not_an_enrichment_signature() {
    let fixture = Fixture::new();
    let ((cid, event), signature) = fixture.signed_pair();
    let key = DeviceKey::load(&fixture.keys.path().join("elohim/device/ed25519.seed")).unwrap();
    let actor = signature_hex(&key.sign(&record_signing_message(&cid.to_string())));
    fixture.rewrite(vec![
        FlowRecord::Event(event),
        signature_by(&signature, &fixture.did, &actor),
    ]);
    let read = read_enrichments(fixture.root.path()).unwrap();
    assert!(matches!(
        read.enrichments[0].signature,
        SignatureStanding::Invalid { .. }
    ));
}

#[test]
fn an_older_unsigned_enrichment_reads_unsigned_and_keeps_its_bytes() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict();
    // The exact event shape the writer appended before it signed.
    let record = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef(fixture.did.clone()),
        receiver: AgentRef("repo:test/enrichment".into()),
        resource: verdict,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "run-note".into(),
        },
        process: None,
        in_scope_of: atom_cid(&"scope".to_string()).unwrap(),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-11-25T00:00:00Z".into(),
        classified_as: vec![
            "run:observation".into(),
            ".".into(),
            "reason:re-executed".into(),
            "measure:attestation-enrichment@1".into(),
            "value:1".into(),
            "unit:enrichments".into(),
            format!("env:closure={CLOSURE}"),
            format!("env:commit={COMMIT}"),
            format!("env:device={}", fixture.did),
            "env:kind=re-executed".into(),
            "env:method=gate-v3/judge-v1".into(),
            "env:outcome=green".into(),
            format!("env:project={PROJECT}"),
            format!("env:verdict={verdict}"),
        ],
    });
    let cid = fixture.append(record);
    let bytes = fixture.log();

    let (clean, read) = fixture.verify();
    assert!(clean, "unsigned is a standing, not a fault");
    assert_eq!(read["enrichments"][0]["cid"], cid.to_string());
    assert_eq!(read["enrichments"][0]["signature"]["standing"], "unsigned");

    // The same tuple replayed finds it, reports it unsigned and signs nothing after the fact.
    let replay = success_json(fixture.enrich(&verdict.to_string(), "green", &[]));
    assert_eq!(replay["appended"], false);
    assert_eq!(replay["cid"], cid.to_string());
    assert_eq!(replay["signature"]["standing"], "unsigned");
    assert_eq!(fixture.log(), bytes);

    // A new enrichment beside it is signed, and the older record's bytes and standing hold.
    success_json(fixture.enrich(&verdict.to_string(), "red", &[]));
    assert!(fixture.log().starts_with(&bytes));
    let read = read_enrichments(fixture.root.path()).unwrap();
    assert_eq!(read.enrichments[0].signature, SignatureStanding::Unsigned);
    assert!(matches!(
        read.enrichments[1].signature,
        SignatureStanding::Signed { .. }
    ));
}

#[test]
fn verify_only_reads_and_refuses_the_writers_arguments() {
    let fixture = Fixture::new();
    let verdict = fixture.verdict();
    let output = fixture.enrich(&verdict.to_string(), "green", &["--verify"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--verify takes no other argument"));
    assert!(enrichment_events(&fixture.records()).is_empty());
}
