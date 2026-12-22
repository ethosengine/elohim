//! Storage-only second path. The local device tests both custody outputs before
//! signing a set. A sibling's advertisement can never activate it.
use super::*;
use crate::device_key::{self, DeviceKey};
use elohim_epr_rea::{
    EdgeSpec, FlowEvent, FlowRecord, FlowStore, Magnitude, ProcessSpec, ReaVerb, StageSpec,
    ValidatorRef,
};
use serde::Deserialize;
use std::{fs, process::Command};

const ORACLE: &str = include_str!("storage_conformance.py");
const BODY: &[u8] = b"Elohim K7\x00storage\xff\n";
fn host_class(host: &host_contract::Provides) -> ArtifactResult<String> {
    use host_contract::{names::axis, AxisId, AxisValue};
    let Some(AxisValue::Names(names)) = host.observed(&AxisId(axis::ISA_X86.into())) else {
        return Err(failure("unobserved host ISA"));
    };
    Ok(format!("linux-x86_64:{}", digest(names)?))
}
fn failure(why: impl std::fmt::Display) -> ArtifactError {
    ArtifactError::Gap(format!("storage variant: {why}"))
}
fn digest(value: &impl Serialize) -> ArtifactResult<BlobCid> {
    Ok(BlobCid::compute_bytes(&serde_json::to_vec(value)?))
}
fn suite() -> ArtifactResult<BlobCid> {
    digest(&ProcessSpec {
        id: format!(
            "storage-conformance:{}",
            BlobCid::compute_bytes(include_bytes!("storage-floor.json"))
        ),
        version: 1,
        stages: ["storage", "tested"]
            .map(|name| StageSpec {
                name: name.into(),
                artifact_kind: "elohim-storage".into(),
            })
            .into(),
        edges: vec![EdgeSpec {
            from: "storage".into(),
            to: "tested".into(),
            meaningful: true,
            validators: vec![
                ValidatorRef {
                    id: BlobCid::compute_bytes(ORACLE.as_bytes()).to_string(),
                },
                ValidatorRef {
                    id: BlobCid::compute_bytes(BODY).to_string(),
                },
            ],
        }],
    })
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Member {
    key: DerivationKey,
    output: BlobCid,
    manifest: BlobCid,
    producer: String,
    produce: String,
    build_note: String,
    build_ms: u64,
    requires: BlobCid,
    requirements: Vec<u8>,
    proof: FlowEvent,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VariantSet {
    family: BlobCid,
    suite: BlobCid,
    commit: String,
    members: [Member; 2],
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    set: VariantSet,
    signature: Vec<u8>,
}

fn message(cid: &BlobCid) -> Vec<u8> {
    format!("elohim.storage.variant-set@1\n{cid}").into_bytes()
}
fn pin(requested: &BlobCid) -> ArtifactResult<PathBuf> {
    Ok(peer::peer_dir()?.join(format!("storage-{requested}.json")))
}
fn load(requested: &BlobCid) -> ArtifactResult<Signed> {
    let bytes = fs::read(pin(requested)?).map_err(|_| failure("set-not-accepted"))?;
    Ok(serde_json::from_slice(&bytes)?)
}
impl Signed {
    fn verify(&self, device: &str, requested: &BlobCid) -> Result<BlobCid, FetchGap> {
        let set = &self.set;
        let cid = digest(set).map_err(|_| FetchGap::SetNotAccepted)?;
        if set.suite != suite().map_err(|_| FetchGap::SetNotAccepted)?
            || !device_key::verify(device, &message(&cid), &self.signature)
        {
            return Err(FetchGap::SetNotAccepted);
        }
        let [a, b] = &set.members;
        if a.producer != device
            || b.producer == device
            || a.key.method != b.key.method
            || a.key.input == b.key.input
            || key_cid(&a.key).map_err(|_| FetchGap::NotInSet)? != *requested
        {
            return Err(FetchGap::NotInSet);
        }
        let host = ark_supervisor::host::observe_host();
        for m in &set.members {
            let proof = &m.proof;
            if proof.action != ReaVerb::Affirm
                || proof.provider != AgentRef(device.into())
                || proof.resource != *m.output.as_cid()
                || proof.process != Some(*set.suite.as_cid())
                || proof.in_scope_of != *set.family.as_cid()
                || proof.classified_as
                    != [
                        "storage-conformance",
                        &host_class(&host).map_err(|_| FetchGap::AttestationInsufficient)?,
                    ]
                || proof.receiver != AgentRef(m.producer.clone())
                || m.build_note.is_empty()
                || !m.requires.verifies(&m.requirements)
            {
                return Err(FetchGap::AttestationInsufficient);
            }
            crate::bin::sibling::admitted_requirements(&host, &m.requirements)
                .map_err(|reason| FetchGap::IncompatibleRequirements { reason })?;
        }
        Ok(cid)
    }
}

pub(crate) fn check_request(r: &FetchRequest, device: &str) -> Result<(), FetchGap> {
    let FetchAuthority::Variant {
        requested_key,
        variant_set,
        produce,
        key,
        ..
    } = &r.authority
    else {
        return Err(FetchGap::NotInSet);
    };
    let signed = load(requested_key).map_err(|_| FetchGap::SetNotAccepted)?;
    let cid = signed.verify(device, requested_key)?;
    let m = &signed.set.members[1];
    if cid != *variant_set
        || produce != &m.produce
        || &m.key != key.as_ref()
        || m.output != r.output
        || r.inputs_only
        || r.holders.len() != 1
        || r.holders[0].device != m.producer
        || r.holders[0].manifest != m.manifest
    {
        return Err(FetchGap::NotInSet);
    }
    Ok(())
}

// Exact line order, names and paths. The signature binds both complete input
// documents by CID, including the compiler rows approved in this test run.
fn compare(a: &str, b: &str) -> ArtifactResult<()> {
    storage_floor::check_profile(a)?;
    storage_floor::check_profile(b)?;
    compiler_delta(a, b)
}
fn compiler_delta(a: &str, b: &str) -> ArtifactResult<()> {
    let mut changed = false;
    let mut seen = std::collections::BTreeSet::new();
    let mut remote = b.split('\n');
    for left in a.split('\n') {
        let right = remote.next().ok_or_else(|| failure("short input"))?;
        if left == right {
            continue;
        }
        let (prefix, x) = left
            .rsplit_once('\t')
            .ok_or_else(|| failure("invalid input"))?;
        let (other, y) = right
            .rsplit_once('\t')
            .ok_or_else(|| failure("invalid input"))?;
        if prefix != other
            || !seen.insert(prefix)
            || !matches!(
                prefix,
                "tool:gcc\t/gcc"
                    | "tool:cc1\t/cc1"
                    | "tool:collect2\t/collect2"
                    | "tool:link-driver\t/gcc"
                    | "tool:link-driver:target\t/gcc"
            )
        {
            return Err(failure(format!("unproven input difference {prefix}")));
        }
        custody::parse_cid(x)?;
        custody::parse_cid(y)?;
        changed |= matches!(
            prefix,
            "tool:gcc\t/gcc" | "tool:cc1\t/cc1" | "tool:collect2\t/collect2"
        );
    }
    if remote.next().is_some() || !changed {
        return Err(failure("distinct compiler fingerprints required"));
    }
    Ok(())
}

fn test_binary(bytes: &[u8]) -> ArtifactResult<bool> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("storage");
    fs::write(&file, bytes)?;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o500))?;
    Ok(Command::new("/usr/bin/python3")
        .args(["-I", "-c", ORACLE])
        .arg(file)
        .arg(BlobCid::compute_bytes(BODY).to_string())
        .arg(BlobCid::compute_bytes(b"absent").to_string())
        .current_dir(dir.path())
        .env_clear()
        .env("HOME", dir.path())
        .env("PATH", "/usr/bin:/bin")
        .status()?
        .success())
}

fn member(
    row: &peer::SiblingArtifact,
    bytes: &[u8],
    device: &str,
    family: &BlobCid,
    method: &MethodDescriptor,
    notes: &Path,
) -> ArtifactResult<Member> {
    let output = BlobCid::compute_bytes(bytes);
    let requires = row
        .requires
        .as_deref()
        .ok_or_else(|| failure("missing requirements"))?;
    let requirements = requires::inline_doc(
        requires,
        row.requires_doc
            .as_deref()
            .ok_or_else(|| failure("missing document"))?,
    )
    .map_err(failure)?;
    if output.to_string() != row.output
        || row.isa_c.as_deref() != Some("x86-64-v2")
        || row
            .gaps
            .iter()
            .any(|g| crate::bin::sibling::unmeasured_axis(g).is_some())
    {
        return Err(failure("attestation-insufficient"));
    }
    crate::bin::sibling::admitted_requirements(
        &ark_supervisor::host::observe_host(),
        &requirements,
    )
    .map_err(failure)?;
    let (build_note, build_ms) = attestation::storage_note(notes, row, &output)?;
    let (extracted, _) = requires::documents(
        bytes,
        Path::new("elohim-storage"),
        None,
        false,
        Some((
            &extract::declared(&method.non_path_inputs),
            &method.cid().map_err(failure)?.to_string(),
        )),
    )?;
    if !extracted.is_some_and(|(cid, doc)| {
        cid.to_string() == requires && doc.as_ref() == requirements.as_slice()
    }) {
        return Err(failure("extracted requirements differ"));
    }
    let class = host_class(&ark_supervisor::host::observe_host())?;
    let proof = FlowEvent {
        action: if test_binary(bytes)? {
            ReaVerb::Affirm
        } else {
            ReaVerb::Dismiss
        },
        provider: AgentRef(device.into()),
        receiver: AgentRef(row.device.clone()),
        resource: *output.as_cid(),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "run".into(),
        },
        process: Some(*suite()?.as_cid()),
        in_scope_of: *family.as_cid(),
        fulfills: vec![],
        satisfies: vec![],
        occurred_at: chrono::Utc::now().to_rfc3339(),
        classified_as: vec!["storage-conformance".into(), class],
    };
    Ok(Member {
        key: inputs::recorded_key(row)?,
        output,
        manifest: custody::parse_cid(&row.manifest)?,
        producer: row.device.clone(),
        produce: row.record.clone(),
        build_note,
        build_ms,
        requires: custody::parse_cid(requires)?,
        requirements,
        proof,
    })
}

pub(super) fn run(args: &[String]) -> ArtifactResult<ExitCode> {
    let [local, sibling, notes, rest @ ..] = args else {
        return Err(ArtifactError::InvalidArguments(usage()));
    };
    let options = Options::parse(rest)?;
    let (closure, _, method) = clean_selection(&options.repo, &read_descriptor(&options)?)?;
    if !storage_floor::selected(&method) {
        return Err(failure("expected storage floor"));
    }
    let family = method.family_cid().map_err(failure)?;
    let found =
        peer::custody_artifacts(&options.repo, options.handle.as_deref()).map_err(failure)?;
    let signer = DeviceKey::load(&device_key::resolve_path()?)?;
    if signer.did_key() != found.device {
        return Err(failure("wrong device"));
    }
    let a = fs::read(local)?;
    let b = fs::read(sibling)?;
    let find = |bytes: &[u8], own: bool| {
        let output = BlobCid::compute_bytes(bytes).to_string();
        let mut rows = found.rows.iter().filter(|r| {
            r.output == output
                && (r.device == found.device) == own
                && r.commit == closure.head
                && r.family.as_deref() == Some(&family.to_string())
                && r.method.as_deref() == Some(&closure.method.to_string())
                && (r.key == closure.key_cid.to_string()) == own
        });
        let row = rows.next().ok_or_else(|| gap(&FetchGap::NotInSet))?;
        if rows.next().is_some() {
            return Err(failure("ambiguous custody"));
        }
        Ok(row)
    };
    let left = find(&a, true)?;
    let right = find(&b, false)?;
    let remote = inputs::recorded_key(right)?;
    inputs::draw_key_document(&options, right, &remote, remote.input.cid(), None)?;
    compare(
        closure
            .input_lines
            .as_deref()
            .ok_or_else(|| failure("no local lines"))?,
        &inputs::read_document(&options, remote.input.cid())?,
    )?;
    let members = [
        member(left, &a, &found.device, &family, &method, &options.repo)?,
        member(right, &b, &found.device, &family, &method, Path::new(notes))?,
    ];
    let set = VariantSet {
        family,
        suite: suite()?,
        commit: closure.head,
        members,
    };
    let cid = digest(&set)?;
    let signed = Signed {
        set,
        signature: signer.sign(&message(&cid)),
    };
    let dir = peer::peer_dir()?;
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer(&mut file, &signed)?;
    file.persist(dir.join(format!("{cid}.json")))
        .map_err(failure)?;
    println!(
        "{}",
        serde_json::json!({"variantSet":cid,"evidence":signed})
    );
    // The same flow transaction serializes pin replacement and dismissal.
    // No crossing slots are attached to private host observations.
    destinations::flow(&found.served_root)?;
    let flow = LocalFlowStore::open(&found.served_root).map_err(failure)?;
    let mut transaction = flow.transaction().map_err(failure)?;
    let path = pin(&closure.key_cid)?;
    for member in &signed.set.members {
        transaction
            .append(FlowRecord::Event(member.proof.clone()))
            .map_err(failure)?;
    }
    if let Err(error) = signed.verify(&found.device, &closure.key_cid) {
        if load(&closure.key_cid).is_ok_and(|old| {
            old.set.members.iter().any(|prior| {
                signed
                    .set
                    .members
                    .iter()
                    .any(|m| m.proof.action == ReaVerb::Dismiss && m.output == prior.output)
            })
        }) {
            fs::remove_file(path)?;
        }
        return Err(gap(&error));
    }
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut file, &signed)?;
    file.persist(path).map_err(failure)?;

    Ok(ExitCode::SUCCESS)
}

pub(super) fn select(
    options: &Options,
    method: &MethodDescriptor,
    key: &DerivationKey,
    found: &peer::SiblingArtifacts,
    records: &[eprfs_peer::SiblingRecord],
    deadline: Instant,
) -> ArtifactResult<(FetchAuthority, eprfs_peer::HolderSelection)> {
    let requested_key = key_cid(key).map_err(failure)?;
    let signed = load(&requested_key).map_err(|_| gap(&FetchGap::SetNotAccepted))?;
    let variant_set = signed
        .verify(&found.device, &requested_key)
        .map_err(|e| gap(&e))?;
    let set = &signed.set;
    if set.family != method.family_cid().map_err(failure)? || set.members[0].key != *key {
        return Err(gap(&FetchGap::NotInSet));
    }
    let m = &set.members[1];
    let producer = key_cid(&m.key).map_err(failure)?;
    let row = found
        .rows
        .iter()
        .find(|r| {
            r.device == m.producer
                && r.record == m.produce
                && r.key == producer.to_string()
                && r.output == m.output.to_string()
                && r.manifest == m.manifest.to_string()
                && r.commit == set.commit
                && r.requires.as_deref() == Some(&m.requires.to_string())
        })
        .ok_or_else(|| gap(&FetchGap::NotInSet))?;
    let mut selection =
        resolve_holders(&producer, records, &found.device, None).map_err(|e| gap(&e))?;
    selection
        .holders
        .retain(|h| h.device == m.producer && h.manifest == m.manifest);
    if selection.output != m.output || selection.holders.len() != 1 {
        return Err(gap(&FetchGap::NotInSet));
    }
    inputs::draw_key_document(options, row, &m.key, m.key.input.cid(), Some(deadline))?;
    compare(
        &inputs::read_document(options, key.input.cid())?,
        &inputs::read_document(options, m.key.input.cid())?,
    )?;
    Ok((
        FetchAuthority::Variant {
            key: Box::new(m.key.clone()),
            key_cid: producer,
            requested_key,
            variant_set,
            produce: m.produce.clone(),
            output: m.output.clone(),
        },
        selection,
    ))
}

pub(super) fn receipt(
    authority: &FetchAuthority,
    device: &str,
) -> ArtifactResult<Option<serde_json::Value>> {
    let FetchAuthority::Variant {
        requested_key,
        variant_set,
        ..
    } = authority
    else {
        return Ok(None);
    };
    let signed = load(requested_key)?;
    if signed.verify(device, requested_key).map_err(|e| gap(&e))? != *variant_set {
        return Err(gap(&FetchGap::SetNotAccepted));
    }
    let m = &signed.set.members[1];
    Ok(Some(
        serde_json::json!({"variantSet":variant_set,"producer":m.producer,"requires":m.requires,
        "produce":m.produce,"suite":signed.set.suite,"proof":FlowRecord::Event(m.proof.clone()).cid().map_err(failure)?.to_string(),"buildNote":m.build_note,
        "producerBuildMs":m.build_ms,"ark":"permit"}),
    ))
}

/// Resolve a completed draw against the same locally signed set the installer checked.
/// A retired or replaced pin leaves its duration unmeasured.
pub(crate) fn draw_duration(
    event: &FlowEvent,
    requested: &str,
    set: &str,
    producer_key: &str,
    produce: &str,
) -> Option<f64> {
    let requested = BlobCid::parse(requested).ok()?;
    let signed = load(&requested).ok()?;
    signed_draw_duration(&signed, event, &requested, set, producer_key, produce)
}

fn signed_draw_duration(
    signed: &Signed,
    event: &FlowEvent,
    requested: &BlobCid,
    set: &str,
    producer_key: &str,
    produce: &str,
) -> Option<f64> {
    let device = &event.provider.0;
    let member = &signed.set.members[1];
    if event.action != ReaVerb::Use
        || event.provider != event.receiver
        || event.classified_as.first()?.as_str() != "custody-blob"
        || !event.classified_as.contains(&format!("produce:{produce}"))
        || signed.verify(device, requested).ok()?.to_string() != set
        || member.produce != produce
        || member.output.as_cid() != &event.resource
        || key_cid(&member.key).ok()?.to_string() != producer_key
        || event.classified_as.get(1)? != &member.manifest.to_string()
    {
        return None;
    }
    Some(member.build_ms as f64 / 1000.0)
}

/// The stored sample of a variant set, and the reader that judges it.
#[cfg(test)]
pub(crate) mod sample {
    use super::*;

    fn blob(label: &str) -> BlobCid {
        BlobCid::compute_bytes(label.as_bytes())
    }

    fn member(producer: &str, input: KeyInput) -> Member {
        Member {
            key: DerivationKey {
                method: blob("method"),
                input,
            },
            output: blob("output"),
            manifest: blob("manifest"),
            producer: producer.into(),
            produce: "produce".into(),
            build_note: "note".into(),
            build_ms: 1,
            requires: blob("requirements"),
            requirements: b"requirements".to_vec(),
            proof: FlowEvent {
                action: ReaVerb::Affirm,
                provider: AgentRef("did:key:own".into()),
                receiver: AgentRef(producer.into()),
                resource: *blob("output").as_cid(),
                quantity: Magnitude::Count {
                    value: 1.0,
                    unit: "run".into(),
                },
                process: Some(*blob("suite").as_cid()),
                in_scope_of: *blob("family").as_cid(),
                fulfills: vec![*blob("commitment").as_cid()],
                satisfies: vec![*blob("intent").as_cid()],
                occurred_at: "2026-01-01T00:00:00Z".into(),
                classified_as: vec!["storage-conformance".into()],
            },
        }
    }

    /// A set with every field set, signed by `signer` as [`run`] signs one.
    pub(crate) fn variant_set(signer: &DeviceKey, inputs: [KeyInput; 2]) -> Vec<u8> {
        let [own, other] = inputs;
        let set = VariantSet {
            family: blob("family"),
            suite: blob("suite"),
            commit: "commit".into(),
            members: [member("did:key:own", own), member("did:key:other", other)],
        };
        let cid = digest(&set).expect("variant set CID");
        serde_json::to_vec(&Signed {
            set,
            signature: signer.sign(&message(&cid)),
        })
        .expect("variant set JSON")
    }

    /// The set decodes and `device` signed it. The verdict on its members needs this host.
    pub(crate) fn read_variant_set(bytes: &[u8], device: &str) -> Result<(), String> {
        let signed: Signed = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let cid = digest(&signed.set).map_err(|error| error.to_string())?;
        if !device_key::verify(device, &message(&cid), &signed.signature) {
            return Err("the variant set's signature does not verify".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compiler_only() {
        let a = BlobCid::compute_bytes(b"a");
        let b = BlobCid::compute_bytes(b"b");
        let left = format!("source\tx\n tool\ntool:gcc\t/gcc\t{a}\nflags\t-v2\n");
        let right = left.replace(&a.to_string(), &b.to_string());
        assert!(compare(&left, &right).is_err());
        compiler_delta(&left, &right).unwrap();
        for bad in [
            left.clone(),
            right.replace("-v2", "-v3"),
            right.replace("source", "recipe"),
            right.replace("/gcc", "/cc"),
            format!("{right}extra"),
        ] {
            assert!(compiler_delta(&left, &bad).is_err());
        }
    }
    #[test]
    fn distinct_pinned_profiles_match_in_both_directions() {
        let profile = |source: &str| {
            [
                "gcc",
                "cc1",
                "collect2",
                "link-driver",
                "link-driver:target",
            ]
            .into_iter()
            .map(|name| {
                (
                    name.to_owned(),
                    BlobCid::compute_bytes(format!("{source}-{name}").as_bytes()).to_string(),
                )
            })
            .collect::<BTreeMap<_, _>>()
        };
        let profiles = [profile("first"), profile("second")];
        let document = |profile: &BTreeMap<String, String>| {
            profile
                .iter()
                .map(|(name, cid)| {
                    let path = if name.starts_with("link-driver") {
                        "gcc"
                    } else {
                        name
                    };
                    format!("tool:{name}\t/{path}\t{cid}\n")
                })
                .collect::<String>()
        };
        let a = document(&profiles[0]);
        let b = document(&profiles[1]);
        for (local, remote) in [(&a, &b), (&b, &a)] {
            storage_floor::match_profile(local, &profiles).unwrap();
            storage_floor::match_profile(remote, &profiles).unwrap();
            compiler_delta(local, remote).unwrap();
        }
        let mixed = a.replace(&profiles[0]["cc1"], &profiles[1]["cc1"]);
        assert!(storage_floor::match_profile(&mixed, &profiles).is_err());
    }

    #[test]
    fn exact_profile_only() {
        let policy: serde_json::Value =
            serde_json::from_str(include_str!("storage-floor.json")).unwrap();
        for profile in policy["compilerProfiles"].as_array().unwrap() {
            let lines = profile
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, cid)| {
                    let path = if name.starts_with("link-driver") {
                        "gcc"
                    } else {
                        name
                    };
                    format!("tool:{name}\t/{path}\t{}\n", cid.as_str().unwrap())
                })
                .collect::<String>();
            storage_floor::check_profile(&lines).unwrap();
            assert!(storage_floor::check_profile(&lines.repeat(2)).is_err());
            assert!(storage_floor::check_profile(&lines.replace("/gcc", "/other")).is_err());
            assert!(storage_floor::check_profile(&lines.replace(
                profile["cc1"].as_str().unwrap(),
                profile["gcc"].as_str().unwrap()
            ))
            .is_err());
        }
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn set_signature_and_verdict_are_both_required() {
        let dir = tempfile::tempdir().unwrap();
        let signer = DeviceKey::load_or_generate(&dir.path().join("device/ed25519.seed")).unwrap();
        let device = signer.did_key();
        let family = BlobCid::compute_bytes(b"family");
        let suite = suite().unwrap();
        let class = host_class(&ark_supervisor::host::observe_host()).unwrap();
        let requirements=br#"[{"axis":"arch","predicate":{"kind":"equal","value":"x86_64"},"source":"extracted"},{"axis":"os","predicate":{"kind":"equal","value":"linux"},"source":"extracted"}]"#;
        let member = |producer: &str| {
            let output = BlobCid::compute_bytes(producer.as_bytes());
            let key = DerivationKey {
                method: BlobCid::compute(b"method"),
                input: KeyInput::Raw(output.clone()),
            };
            Member {
                key,
                output: output.clone(),
                manifest: output.clone(),
                producer: producer.into(),
                produce: "record".into(),
                build_note: "note".into(),
                build_ms: 1,
                requires: BlobCid::compute_bytes(requirements),
                requirements: requirements.to_vec(),
                proof: FlowEvent {
                    action: ReaVerb::Affirm,
                    provider: AgentRef(device.clone()),
                    receiver: AgentRef(producer.into()),
                    resource: *output.as_cid(),
                    quantity: Magnitude::Count {
                        value: 1.,
                        unit: "run".into(),
                    },
                    process: Some(*suite.as_cid()),
                    in_scope_of: *family.as_cid(),
                    fulfills: vec![],
                    satisfies: vec![],
                    occurred_at: "2026-12-17T00:00:00Z".into(),
                    classified_as: vec!["storage-conformance".into(), class.clone()],
                },
            }
        };
        let members = [member(&device), member("other")];
        let requested = key_cid(&members[0].key).unwrap();
        let set = VariantSet {
            family,
            suite,
            commit: "test".into(),
            members,
        };
        let cid = digest(&set).unwrap();
        let signed = Signed {
            set,
            signature: signer.sign(&message(&cid)),
        };
        let mut signed: Signed =
            serde_json::from_slice(&serde_json::to_vec(&signed).unwrap()).unwrap();
        assert_eq!(signed.verify(&device, &requested), Ok(cid.clone()));
        assert_eq!(signed.verify(&device, &cid), Err(FetchGap::NotInSet));
        let member = &signed.set.members[1];
        let key = key_cid(&member.key).unwrap().to_string();
        let mut draw = member.proof.clone();
        draw.action = ReaVerb::Use;
        draw.receiver = draw.provider.clone();
        draw.classified_as = vec![
            "custody-blob".into(),
            member.manifest.to_string(),
            format!("produce:{}", member.produce),
        ];
        let duration = |event: &FlowEvent| {
            signed_draw_duration(
                &signed,
                event,
                &requested,
                &cid.to_string(),
                &key,
                &member.produce,
            )
        };
        assert_eq!(duration(&draw), Some(0.001));
        draw.resource = *signed.set.members[0].output.as_cid();
        assert_eq!(duration(&draw), None);
        signed.set.members[1].proof.action = ReaVerb::Dismiss;
        assert_eq!(
            signed.verify(&device, &requested),
            Err(FetchGap::SetNotAccepted)
        );
        signed.signature = signer.sign(&message(&digest(&signed.set).unwrap()));
        assert_eq!(
            signed.verify(&device, &requested),
            Err(FetchGap::AttestationInsufficient)
        );
        signed.set.members.swap(0, 1);
        assert_eq!(
            signed.verify(&device, &requested),
            Err(FetchGap::SetNotAccepted)
        );
    }
}
