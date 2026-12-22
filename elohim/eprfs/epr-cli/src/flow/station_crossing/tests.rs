//! Station records cross (design 2026-12-13 §3–§8, §10): the closed schema, the envelope filter,
//! the one repair pass with its incarnation and backfill, the serve statement and its cache, and
//! how a receiver reads crossed chains. Every store here is a scratch repository.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use cid::Cid;
use elohim_epr_rea::{
    AgentRef, Commitment, CommitmentState, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb,
    ResourceSpec, SidecarFlowStore,
};

use super::*;
use crate::device_key::DeviceKey;

const REPO: &str = "repo:ethosengine/elohim";

/// A scratch checkout: a repository declaration, one commit, and an empty flow store.
fn checkout() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join(".epr-meta")).unwrap();
    std::fs::write(
        dir.path().join(".epr-meta/repository.yaml"),
        format!("version: 1\nagent: {REPO}\n"),
    )
    .unwrap();
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .current_dir(dir.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .status()
            .expect("git");
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "fixture"]);
    dir
}

/// A scratch checkout whose store was incarnated before any station record.
fn incarnated() -> tempfile::TempDir {
    let dir = checkout();
    let done = repair(dir.path(), Mode::Write, &[]);
    assert!(done.incarnated);
    dir
}

fn scope() -> Cid {
    atom_cid(&"repo-scope".to_string()).unwrap()
}

fn claim(address: &str, at: &str, supersedes: Option<&Cid>) -> FlowRecord {
    let (habit, name) = address.rsplit_once('/').unwrap();
    let (intent, _) = intent_for(habit, name).unwrap();
    let mut classified_as = vec!["gap:claimed".to_string(), address.to_string()];
    if let Some(old) = supersedes {
        classified_as.push(format!("supersedes:{old}"));
    }
    FlowRecord::Commitment(Commitment {
        action: ReaVerb::Produce,
        provider: AgentRef("agent:implementer@test".into()),
        receiver: AgentRef(REPO.into()),
        resource_spec: ResourceSpec {
            classified_as,
            quantity: None,
        },
        in_scope_of: scope(),
        valid_from: Some(at.to_string()),
        valid_until: None,
        state: CommitmentState::Active,
        satisfies: vec![intent],
        bound: None,
    })
}

fn note(tag: &str, on: &Cid, slots: &[String], at: &str) -> FlowRecord {
    let mut classified_as = vec![tag.to_string(), on.to_string()];
    classified_as.extend(slots.iter().cloned());
    FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("agent:reviewer@test".into()),
        receiver: AgentRef(REPO.into()),
        resource: *on,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "run-note".into(),
        },
        process: None,
        in_scope_of: scope(),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: at.to_string(),
        classified_as,
    })
}

fn fulfil(commitment: &Cid, at: &str) -> FlowRecord {
    FlowRecord::Event(FlowEvent {
        action: ReaVerb::Produce,
        provider: AgentRef("agent:implementer@test".into()),
        receiver: AgentRef(REPO.into()),
        resource: atom_cid(&format!("report body {at}")).unwrap(),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "report".into(),
        },
        process: None,
        in_scope_of: scope(),
        fulfills: vec![*commitment],
        satisfies: Vec::new(),
        occurred_at: at.to_string(),
        classified_as: vec!["run:fulfillment".into()],
    })
}

fn append(root: &Path, record: FlowRecord) -> Cid {
    SidecarFlowStore::open(root)
        .unwrap()
        .append(record)
        .unwrap()
}

fn records(root: &Path) -> Vec<(Cid, FlowRecord)> {
    SidecarFlowStore::open(root).unwrap().records().unwrap()
}

/// A declared-at commit as an incarnation marker carries it (40 hex).
const COMMIT_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn repair(root: &Path, mode: Mode, declared: &[&str]) -> Repair {
    let declared: BTreeSet<String> = declared.iter().map(|s| s.to_string()).collect();
    ensure_crossings(
        root,
        "did:key:z6MkDeviceB",
        mode,
        &mut |_| Ok(declared.clone()),
        || [7u8; 16],
    )
    .expect("repair")
}

/// The five kinds on station `h/a`: a claim, its fulfilment, a verdict, an appointment and an
/// acceptance with `verdict`.
fn five_kinds(root: &Path, verdict: &str) -> Cid {
    let c = append(root, claim("h/a", "2026-12-13T10:00:00Z", None));
    let f = append(root, fulfil(&c, "2026-12-13T10:01:00Z"));
    let review = append(
        root,
        note(
            "run:verdict",
            &c,
            &["verdict:approved".into(), "reason:looks right".into()],
            "2026-12-13T10:02:00Z",
        ),
    );
    append(
        root,
        note(
            "run:ruling",
            &c,
            &["appoint:bafyreiactor".into()],
            "2026-12-13T10:03:00Z",
        ),
    );
    append(
        root,
        note(
            "run:verdict",
            &c,
            &[
                "purpose:acceptance".into(),
                format!("verdict:{verdict}"),
                format!("review:{review}"),
                format!("fulfillment:{f}"),
            ],
            "2026-12-13T10:04:00Z",
        ),
    );
    c
}

fn envelopes(root: &Path) -> Vec<(Cid, FlowEvent)> {
    records(root)
        .into_iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Event(e) if e.classified_as.first().map(String::as_str) == Some(TAG) => {
                Some((cid, e))
            }
            _ => None,
        })
        .collect()
}

/// B's envelopes as A's fold appends them: a `via:` slot, the same CIDs inside.
fn folded(root: &Path, device: &str) -> Vec<(Cid, FlowRecord)> {
    envelopes(root)
        .into_iter()
        .map(|(_, mut e)| {
            e.classified_as.push(format!("via:{device}"));
            let record = FlowRecord::Event(e);
            (record.cid().unwrap(), record)
        })
        .collect()
}

// --- the closed schema --------------------------------------------------------------------------

#[test]
fn every_derived_envelope_holds_the_closed_schema() {
    let b = incarnated();
    five_kinds(b.path(), "approved");
    let done = repair(b.path(), Mode::Write, &[]);
    assert_eq!(done.appended, 5, "{done:?}");
    let kinds: Vec<String> = envelopes(b.path())
        .iter()
        .map(|(_, e)| {
            validate(e).expect("valid");
            slot(&e.classified_as, "reason:").unwrap().to_string()
        })
        .collect();
    assert_eq!(kinds, KINDS);
}

#[test]
fn the_validator_refuses_every_departure_from_the_schema() {
    let b = incarnated();
    five_kinds(b.path(), "approved");
    repair(b.path(), Mode::Write, &[]);
    let (_, good) = envelopes(b.path()).remove(1);
    let mut cases: Vec<(&str, FlowEvent)> = Vec::new();
    let mut linked = good.clone();
    linked.fulfills.push(scope());
    cases.push(("fulfills", linked));
    let mut extra = good.clone();
    extra.classified_as.push("note:extra".into());
    cases.push(("extra slot", extra));
    let mut twice = good.clone();
    let record = twice
        .classified_as
        .iter()
        .find(|s| s.starts_with("record:"))
        .cloned()
        .unwrap();
    twice.classified_as.push(record);
    cases.push(("duplicated slot", twice));
    let mut missing = good.clone();
    missing.classified_as.retain(|s| !s.starts_with("record:"));
    cases.push(("missing record", missing));
    let mut resource = good.clone();
    resource.resource = scope();
    cases.push(("resource is not record", resource));
    let mut big = good.clone();
    big.classified_as.push(format!("prose:{}", "x".repeat(399)));
    big.provider = AgentRef("p".repeat(1800));
    cases.push(("over 2 KiB", big));
    let mut off = good.clone();
    for s in &mut off.classified_as {
        if s.starts_with("reason:") {
            *s = "reason:ruling".into();
        }
    }
    cases.push(("kind off the list", off));
    for (why, event) in cases {
        assert!(validate(&event).is_err(), "{why} admitted");
    }
    validate(&good).expect("the original passes");
}

#[test]
fn a_station_record_measure_note_is_reserved() {
    let mut event = FlowEvent {
        classified_as: vec![
            "run:observation".into(),
            ".".into(),
            format!("measure:{MEASURE}"),
        ],
        ..match fulfil(&scope(), "t") {
            FlowRecord::Event(e) => e,
            _ => unreachable!(),
        }
    };
    assert!(is_crossing_envelope(&event));
    event.classified_as[2] = "measure:other@1".into();
    assert!(!is_crossing_envelope(&event));
}

// --- the envelope filter ------------------------------------------------------------------------

#[test]
fn envelopes_and_the_incarnation_are_not_local_records() {
    let b = incarnated();
    five_kinds(b.path(), "approved");
    let before: Vec<Cid> = local_records(records(b.path()))
        .iter()
        .map(|(cid, _)| *cid)
        .collect();
    assert_eq!(
        before.len(),
        5,
        "the incarnation record is not a local record"
    );
    repair(b.path(), Mode::Write, &[]);
    let after = local_records(records(b.path()));
    assert_eq!(
        after.iter().map(|(cid, _)| *cid).collect::<Vec<_>>(),
        before,
        "the local ledger reads exactly as it did without envelopes"
    );
    let mut with_folded = records(b.path());
    with_folded.extend(folded(b.path(), "did:key:z6MkOther"));
    assert_eq!(local_records(with_folded).len(), before.len());
}

// --- the repair pass ----------------------------------------------------------------------------

#[test]
fn the_repair_pass_is_idempotent_and_derives_identical_bytes() {
    let b = incarnated();
    five_kinds(b.path(), "approved");
    let first = repair(b.path(), Mode::Write, &[]);
    assert_eq!(first.appended, 5);
    let bytes = std::fs::read(b.path().join(".eprfs/status/flows.jsonl")).unwrap();
    let again = repair(b.path(), Mode::Write, &[]);
    assert_eq!((again.appended, again.crossed, again.missing), (0, 5, 0));
    assert!(!again.incarnated);
    assert_eq!(
        bytes,
        std::fs::read(b.path().join(".eprfs/status/flows.jsonl")).unwrap()
    );
}

#[test]
fn a_check_writes_nothing_and_counts_what_is_missing() {
    let b = checkout();
    // An absent store reads unassessed: nothing is missing yet, and nothing was judged.
    assert_eq!(
        repair(b.path(), Mode::Check, &[]),
        Repair {
            unassessed: true,
            ..Repair::default()
        }
    );
    assert!(!b.path().join(".eprfs/status/flows.jsonl").exists());
    repair(b.path(), Mode::Write, &[]);
    five_kinds(b.path(), "approved");
    repair(b.path(), Mode::Write, &[]);
    let c = append(b.path(), claim("h/b", "2026-12-13T11:00:00Z", None));
    append(b.path(), fulfil(&c, "2026-12-13T11:01:00Z"));
    let log = b.path().join(".eprfs/status/flows.jsonl");
    let bytes = std::fs::read(&log).unwrap();
    let check = repair(b.path(), Mode::Check, &[]);
    assert_eq!((check.missing, check.appended), (2, 0));
    assert_eq!(bytes, std::fs::read(&log).unwrap());
    let written = repair(b.path(), Mode::Write, &[]);
    assert_eq!(written.appended, 2);
}

#[test]
fn a_record_without_its_event_is_repaired_and_the_chain_holds() {
    let b = incarnated();
    let c = append(b.path(), claim("h/a", "2026-12-13T10:00:00Z", None));
    repair(b.path(), Mode::Write, &[]);
    // A verb crashed after its record: the next pass appends the event, after `c`'s.
    let f = append(b.path(), fulfil(&c, "2026-12-13T10:01:00Z"));
    let done = repair(b.path(), Mode::Write, &[]);
    assert_eq!(done.appended, 1);
    let events = envelopes(b.path());
    let (claim_event, _) = &events[0];
    let (_, fulfil_event) = &events[1];
    assert_eq!(
        slot(&fulfil_event.classified_as, "record:"),
        Some(f.to_string().as_str())
    );
    assert_eq!(
        slot(&fulfil_event.classified_as, "prev:"),
        Some(claim_event.to_string().as_str())
    );
}

#[test]
fn the_incarnation_pass_backfills_only_what_its_commit_declares() {
    let b = checkout();
    // Before the incarnation: one station declared at the commit, one declared later.
    let declared = append(b.path(), claim("h/a", "2026-12-13T09:00:00Z", None));
    let later = append(b.path(), claim("h/later", "2026-12-13T09:01:00Z", None));
    let first = repair(b.path(), Mode::Write, &["h/a"]);
    assert!(first.incarnated);
    assert_eq!((first.backfill, first.appended), (1, 1));
    // After it, a fulfilment of the local-only claim crosses, rooted at itself.
    append(b.path(), fulfil(&later, "2026-12-13T10:00:00Z"));
    let second = repair(b.path(), Mode::Write, &["h/a"]);
    assert_eq!(second.appended, 1);
    let carried: Vec<String> = envelopes(b.path())
        .iter()
        .filter_map(|(_, e)| slot(&e.classified_as, "record:").map(str::to_string))
        .collect();
    assert!(carried.contains(&declared.to_string()));
    assert!(!carried.contains(&later.to_string()));
    let incarnation = first.incarnation.unwrap();
    assert!(envelopes(b.path())
        .iter()
        .all(|(_, e)| slot(&e.classified_as, "store:") == Some(incarnation.as_str())));
    assert!(has_crossings(&records(b.path())));
}

#[test]
fn an_interrupted_incarnation_pass_repaired_picks_the_same_backfill() {
    let b = checkout();
    append(b.path(), claim("h/a", "2026-12-13T09:00:00Z", None));
    append(b.path(), claim("h/b", "2026-12-13T09:01:00Z", None));
    // The incarnation record was written, and the process died before its backfill.
    let event = incarnation_event(
        "did:key:z6MkDeviceB",
        AgentRef(REPO.into()),
        scope(),
        "2026-12-13T09:30:00Z",
        COMMIT_A,
        [1u8; 16],
    )
    .unwrap();
    append(b.path(), FlowRecord::Event(event));
    let mut asked = Vec::new();
    let done = ensure_crossings(
        b.path(),
        "did:key:z6MkDeviceB",
        Mode::Write,
        &mut |commit| {
            asked.push(commit.to_string());
            Ok(["h/a".to_string()].into())
        },
        || unreachable!("no second incarnation"),
    )
    .unwrap();
    assert_eq!(asked, vec![COMMIT_A], "judged against the recorded commit");
    assert_eq!(
        (done.backfill, done.appended, done.incarnated),
        (1, 1, false)
    );
}

#[test]
fn two_fresh_stores_with_the_same_first_record_have_distinct_incarnations() {
    let (one, two) = (checkout(), checkout());
    for b in [&one, &two] {
        append(b.path(), claim("h/a", "2026-12-13T09:00:00Z", None));
    }
    let a = ensure_crossings(
        one.path(),
        "d",
        Mode::Write,
        &mut |_| Ok(BTreeSet::new()),
        || [1; 16],
    )
    .unwrap();
    let b = ensure_crossings(
        two.path(),
        "d",
        Mode::Write,
        &mut |_| Ok(BTreeSet::new()),
        || [2; 16],
    )
    .unwrap();
    assert_ne!(a.incarnation, b.incarnation);
}

// --- the statement and its cache ----------------------------------------------------------------

fn device_key(dir: &Path, name: &str) -> DeviceKey {
    let keys = dir.join("keys");
    std::fs::create_dir_all(&keys).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&keys, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    DeviceKey::load_or_generate(&keys.join(name)).expect("device key")
}

fn statement(key: &DeviceKey, repository: &str, stores: Vec<String>) -> SignedStatement {
    Statement {
        version: STATEMENT_VERSION.into(),
        device: key.did_key(),
        chain_root: "did:key:root".into(),
        repository: repository.into(),
        stores,
        lane_v1: None,
        lane_ready_v1: None,
        awareness_v1: None,
    }
    .sign(|message| key.sign(message))
}

#[test]
fn the_cache_takes_only_a_verified_statement_from_a_higher_seq() {
    let a = checkout();
    let key = device_key(a.path(), "b");
    let other = device_key(a.path(), "c");
    let did = key.did_key();
    let newer = statement(&key, REPO, vec!["s1".into(), "s2".into()]);
    assert!(cache_statement(a.path(), &did, 5, "r5", &newer.to_bytes(), None).unwrap());
    // A replayed or lower head never replaces it, even with a statement that verifies.
    let older = statement(&key, REPO, vec!["s1".into()]);
    assert!(!cache_statement(a.path(), &did, 5, "r5", &older.to_bytes(), None).unwrap());
    assert!(!cache_statement(a.path(), &did, 4, "r4", &older.to_bytes(), None).unwrap());
    assert_eq!(
        BindingCache::load(a.path()).devices[&did].statement,
        newer,
        "the newer list stands"
    );
    // A statement signed under another key does not verify for this device.
    let forged = statement(&other, REPO, vec!["s9".into()]);
    let mut forged_for_b = forged.clone();
    forged_for_b.statement.device = did.clone();
    assert!(cache_statement(a.path(), &did, 9, "r9", &forged_for_b.to_bytes(), None).is_err());
}

// --- how a receiver reads -----------------------------------------------------------------------

fn read(
    records: &[(Cid, FlowRecord)],
    cache: &BindingCache,
    admitted: bool,
) -> Vec<CrossedReading> {
    let declared: BTreeMap<String, String> = [
        ("h/a".to_string(), String::new()),
        ("h/b".to_string(), String::new()),
    ]
    .into();
    readings_with(records, &declared, cache, &|_| admitted, Some(REPO))
}

/// B's store with `build` run on it, repaired; A's view of it with B's statement cached.
fn crossed(build: impl FnOnce(&Path)) -> (Vec<(Cid, FlowRecord)>, BindingCache, String) {
    crossed_with_nonce([7; 16], build)
}

fn crossed_with_nonce(
    nonce: [u8; 16],
    build: impl FnOnce(&Path),
) -> (Vec<(Cid, FlowRecord)>, BindingCache, String) {
    let b = checkout();
    ensure_crossings(
        b.path(),
        "did:key:z6MkDeviceB",
        Mode::Write,
        &mut |_| Ok(BTreeSet::new()),
        || nonce,
    )
    .unwrap();
    build(b.path());
    let done = repair(b.path(), Mode::Write, &[]);
    let key = device_key(b.path(), "b");
    let did = key.did_key();
    let a = checkout();
    let signed = statement(&key, REPO, vec![done.incarnation.unwrap()]);
    cache_statement(a.path(), &did, 1, "r1", &signed.to_bytes(), None).unwrap();
    (folded(b.path(), &did), BindingCache::load(a.path()), did)
}

#[test]
fn a_bound_chain_reads_each_kind_and_counts_nothing() {
    let (records, cache, did) = crossed(|b| {
        five_kinds(b, "approved");
    });
    let device = short_device(&did);
    let readings = read(&records, &cache, true);
    assert_eq!(readings.len(), 1);
    let reading = &readings[0];
    assert!(reading.bound);
    assert_eq!(reading.recorded_state, Some("accepted"));
    assert_eq!(reading.served_by, [did]);
    assert!(!reading.claimed, "a fulfilled claim is not standing");
    assert_eq!(
        reading.lines,
        vec![
            format!("fulfilled on {device}"),
            format!("reviewed on {device}: approved"),
            format!("appointed on {device}"),
            format!("accepted on {device}"),
        ]
    );
}

#[test]
fn a_standing_claim_reads_claimed_on_as_an_annotation() {
    let (records, cache, did) = crossed(|b| {
        append(b, claim("h/a", "2026-12-13T10:00:00Z", None));
    });
    let readings = readings_with(
        &records,
        &[("h/a".to_string(), String::new())].into(),
        &cache,
        &|_| true,
        Some(REPO),
    );
    assert_eq!(
        readings[0].lines,
        vec![format!("claimed on {}", short_device(&did))]
    );
    assert_eq!(
        claimed_elsewhere(&readings).get("h/a"),
        Some(&short_device(&did))
    );
}

#[test]
fn changes_requested_reads_refused_and_a_superseded_acceptance_is_history() {
    let (records, cache, did) = crossed(|b| {
        let c = five_kinds(b, "changes-requested");
        let previous = records(b)
            .iter()
            .rev()
            .find_map(|(cid, r)| match r {
                FlowRecord::Event(e) if slot(&e.classified_as, "purpose:").is_some() => Some(*cid),
                _ => None,
            })
            .unwrap();
        let review = records(b)
            .iter()
            .find_map(|(cid, r)| match r {
                FlowRecord::Event(e)
                    if e.classified_as[0] == "run:verdict"
                        && slot(&e.classified_as, "purpose:").is_none() =>
                {
                    Some(*cid)
                }
                _ => None,
            })
            .unwrap();
        append(
            b,
            note(
                "run:verdict",
                &c,
                &[
                    "purpose:acceptance".into(),
                    "verdict:approved".into(),
                    format!("review:{review}"),
                    format!("supersedes:{previous}"),
                ],
                "2026-12-13T10:05:00Z",
            ),
        );
    });
    let device = short_device(&did);
    let lines = &read(&records, &cache, true)[0].lines;
    assert!(
        lines.contains(&format!("accepted on {device}")),
        "{lines:?}"
    );
    assert!(
        lines.contains(&format!("history on {device}: 1 superseded acceptance(s)")),
        "{lines:?}"
    );
    let (records, cache, did) = crossed(|b| {
        five_kinds(b, "changes-requested");
    });
    let rows = read(&records, &cache, true);
    assert_eq!(rows[0].recorded_state, Some("fulfilled"));
    let lines = &rows[0].lines;
    assert!(lines.contains(&format!(
        "acceptance refused on {}: changes requested",
        short_device(&did)
    )));
}

#[test]
fn unbound_records_only_inform() {
    let (records, cache, _) = crossed(|b| {
        append(b, claim("h/a", "2026-12-13T10:00:00Z", None));
    });
    // Not admitted now: a contested or revoked device's folded records stop binding.
    let readings = read(&records, &cache, false);
    assert!(!readings[0].bound && !readings[0].claimed);
    assert!(readings[0].served_by.is_empty());
    assert_eq!(readings[0].recorded_state, None);
    assert!(readings[0].lines[0].starts_with("crossed, not bound"));
    // No statement at all.
    let readings = read(&records, &BindingCache::default(), true);
    assert!(!readings[0].claimed);
    // A statement naming another repository, or not listing the store.
    for (repository, stores) in [("repo:other/elsewhere", None), (REPO, Some(vec![]))] {
        let mut changed = cache.clone();
        let held = changed.devices.values_mut().next().unwrap();
        held.statement.statement.repository = repository.into();
        if let Some(stores) = stores {
            held.statement.statement.stores = stores;
        }
        let readings = read(&records, &changed, true);
        assert!(!readings[0].claimed && !readings[0].bound, "{repository}");
    }
}

#[test]
fn an_undeclared_station_reads_not_declared_here() {
    let (records, cache, _) = crossed(|b| {
        append(b, claim("h/elsewhere", "2026-12-13T10:00:00Z", None));
    });
    let readings = read(&records, &cache, true);
    assert!(readings[0].lines[0].starts_with("not declared here"));
    assert_eq!(readings[0].recorded_state, None);
    assert!(!readings[0].claimed);
}

#[test]
fn a_gap_holds_the_prefix_and_a_fork_reads_contested() {
    let (mut records, cache, did) = crossed(|b| {
        let c = append(b, claim("h/a", "2026-12-13T10:00:00Z", None));
        append(b, fulfil(&c, "2026-12-13T10:01:00Z"));
        append(
            b,
            note(
                "run:verdict",
                &c,
                &["verdict:approved".into()],
                "2026-12-13T10:02:00Z",
            ),
        );
    });
    let device = short_device(&did);
    let report_count = |rows: &[_], admitted| {
        let mut count = 0;
        visit_chains(
            rows,
            &[(String::from("h/a"), String::new())].into(),
            &cache,
            &|_| admitted,
            Some(REPO),
            &mut |address, chain| {
                assert_eq!(address, "h/a");
                count += chain
                    .iter()
                    .filter(|r| r.kind == "fulfil" && r.device == did)
                    .count();
            },
        );
        count
    };
    assert_eq!(report_count(&records, true), 1);
    assert_eq!(
        read(&records, &cache, true)[0].recorded_state,
        Some("fulfilled")
    );
    assert_eq!(report_count(&records, false), 0);
    // Reversed delivery reads the same state.
    let mut reversed = records.clone();
    reversed.reverse();
    assert_eq!(
        read(&reversed, &cache, true)[0].lines,
        read(&records, &cache, true)[0].lines
    );
    // A partial fold: the fulfilment has not arrived; the verdict waits past the gap.
    let partial: Vec<_> = records
        .iter()
        .filter(|(_, r)| match r {
            FlowRecord::Event(e) => slot(&e.classified_as, "reason:") != Some("fulfil"),
            _ => true,
        })
        .cloned()
        .collect();
    assert_eq!(report_count(&partial, true), 0);
    let lines = &read(&partial, &cache, true)[0].lines;
    assert_eq!(
        lines,
        &vec![
            format!("claimed on {device}"),
            format!("pending from {device}: 1"),
        ]
    );
    // A fork a later fold reveals: a second event naming the same `prev:`.
    let (_, FlowRecord::Event(second)) = &records[1] else {
        panic!("an event")
    };
    let mut fork = second.clone();
    fork.occurred_at = "2026-12-13T12:00:00Z".into();
    let record = FlowRecord::Event(fork);
    records.push((record.cid().unwrap(), record));
    assert_eq!(report_count(&records, true), 0);
    let readings = read(&records, &cache, true);
    assert_eq!(readings[0].lines, vec![format!("contested on {device}")]);
    assert_eq!(readings[0].recorded_state, None);
    assert!(!readings[0].claimed, "a fork withdraws what it had shown");
}

// --- review of 592cddbc25: the Phase B fixes ------------------------------------------------------

/// Finding 3: `--root` never carries authority to another checkout. The invoking checkout is
/// compared before the head table is even read.
#[cfg(feature = "peer")]
#[test]
fn authority_refuses_a_root_other_than_the_invoking_checkout() {
    let a = checkout();
    let b = checkout();
    let peer_dir = tempfile::tempdir().unwrap();
    let here = std::fs::canonicalize(a.path()).unwrap();
    let error = served_store_authority_in(peer_dir.path(), Some(&here), b.path())
        .expect_err("another checkout");
    assert!(
        error.to_string().contains("names another checkout"),
        "{error}"
    );
    let error = served_store_authority_in(peer_dir.path(), None, b.path())
        .expect_err("outside any checkout");
    assert!(
        error.to_string().contains("outside any checkout"),
        "{error}"
    );
    // The invoking checkout itself passes that step, and is refused only for the served store.
    let error = served_store_authority_in(peer_dir.path(), Some(&here), a.path())
        .expect_err("no served store recorded");
    assert!(error.to_string().contains("no served store"), "{error}");
}

/// Finding 5: the served-store set is kept per repository and steward chain, grows only, is
/// replaced whole, and an unreadable set is never read as empty.
#[test]
fn the_served_store_set_is_per_repository_and_chain_and_never_read_as_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        record_served_store(dir.path(), "repo:one", "root", "s1").unwrap(),
        vec!["s1".to_string()]
    );
    // Switching the served repository signs only its own stores.
    assert_eq!(
        record_served_store(dir.path(), "repo:two", "root", "s2").unwrap(),
        vec!["s2".to_string()]
    );
    assert_eq!(
        record_served_store(dir.path(), "repo:one", "another-root", "s3").unwrap(),
        vec!["s3".to_string()]
    );
    assert_eq!(
        record_served_store(dir.path(), "repo:one", "root", "s4").unwrap(),
        vec!["s1".to_string(), "s4".to_string()]
    );
    assert_eq!(
        record_served_store(dir.path(), "repo:one", "root", "s1").unwrap(),
        vec!["s1".to_string(), "s4".to_string()],
        "an incarnation already listed is not added twice"
    );
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        leftovers,
        vec![SERVED_STORES.to_string()],
        "no temporary file is left"
    );
    std::fs::write(dir.path().join(SERVED_STORES), b"[\"s1\"").unwrap();
    assert!(record_served_store(dir.path(), "repo:one", "root", "s5").is_err());
    assert_eq!(
        std::fs::read(dir.path().join(SERVED_STORES)).unwrap(),
        b"[\"s1\"",
        "an unreadable set is left as it was"
    );
}

/// Finding 7: a source record a restored ledger repeats crosses once, and its station's chain
/// stays whole.
#[test]
fn a_repeated_source_record_crosses_once() {
    let b = incarnated();
    let c = claim("h/a", "2026-12-13T10:00:00Z", None);
    let first = append(b.path(), c.clone());
    let second = append(b.path(), c);
    assert_eq!(first, second, "the same record twice");
    append(b.path(), fulfil(&first, "2026-12-13T10:01:00Z"));
    let done = repair(b.path(), Mode::Write, &[]);
    assert_eq!(done.appended, 2, "{done:?}");
    assert_eq!(envelopes(b.path()).len(), 2);
    let again = repair(b.path(), Mode::Write, &[]);
    assert_eq!((again.appended, again.divergent), (0, 0), "{again:?}");
}

/// Finding 8: one store's chain served by two admitted devices reads as one lineage, its copies of
/// one origin envelope one record.
#[test]
fn copies_served_by_two_devices_read_as_one_lineage() {
    let b = incarnated();
    append(b.path(), claim("h/a", "2026-12-13T10:00:00Z", None));
    let done = repair(b.path(), Mode::Write, &[]);
    let store = done.incarnation.unwrap();
    let a = checkout();
    let mut records = Vec::new();
    for name in ["b1", "b2"] {
        let key = device_key(b.path(), name);
        let did = key.did_key();
        let signed = statement(&key, REPO, vec![store.clone()]);
        cache_statement(a.path(), &did, 1, "r1", &signed.to_bytes(), None).unwrap();
        records.extend(folded(b.path(), &did));
    }
    let cache = BindingCache::load(a.path());
    let readings = read(&records, &cache, true);
    assert_eq!(readings.len(), 1, "one lineage");
    assert!(readings[0].bound && readings[0].claimed);
    assert_eq!(readings[0].store, store);
    assert_eq!(readings[0].recorded_state, Some("claimed"));
    assert_eq!(
        readings[0].served_by,
        cache.devices.keys().cloned().collect::<Vec<_>>()
    );
    let one = &readings[0].served_by[1];
    let declared = [("h/a".into(), String::new())].into();
    let restricted = readings_with(&records, &declared, &cache, &|d| d == one, Some(REPO));
    assert_eq!(restricted[0].served_by, std::slice::from_ref(one));
    assert_eq!(restricted[0].recorded_state, Some("claimed"));
    assert!(
        readings[0].lines[0].starts_with("served by 2 devices"),
        "{:?}",
        readings[0].lines
    );
}

#[test]
fn a_delivery_on_other_wording_only_informs() {
    let (records, cache, _) = crossed(|b| {
        let mut record = claim("h/a", "2026-12-13T10:00:00Z", None);
        if let FlowRecord::Commitment(c) = &mut record {
            c.resource_spec
                .classified_as
                .push(format!("{}earlier", stations::WORDING_SLOT));
        }
        let id = append(b, record);
        append(b, fulfil(&id, "2026-12-13T10:01:00Z"));
    });
    let declared = [("h/a".into(), "changed".into())].into();
    let rows = readings_with(&records, &declared, &cache, &|_| true, Some(REPO));
    assert!(rows[0].bound);
    assert_eq!(rows[0].recorded_state, None);
    assert!(rows[0]
        .lines
        .iter()
        .any(|line| line.contains("against other wording")));
}

/// Finding 10: the byte bound is on the origin's bytes, so an envelope just under it still reads
/// after a receiver appends `via:`; and a claim against other wording does not take the station.
#[test]
fn the_bound_is_on_origin_bytes_and_other_wording_does_not_take_the_station() {
    let b = incarnated();
    append(b.path(), claim("h/a", "2026-12-13T10:00:00Z", None));
    repair(b.path(), Mode::Write, &[]);
    let (_, mut origin) = envelopes(b.path()).remove(0);
    while serde_json::to_vec(&origin).unwrap().len() < MAX_EVENT_BYTES - 8 {
        origin.occurred_at.push('0');
    }
    let mut folded = origin.clone();
    folded
        .classified_as
        .push("via:did:key:z6MkSiblingDeviceForTheFixture".into());
    assert!(serde_json::to_vec(&folded).unwrap().len() > MAX_EVENT_BYTES);
    assert_eq!(validate(&folded), Ok(()));

    let (records, cache, _) = crossed(|b| {
        let (intent, _) = intent_for("h", "a").unwrap();
        let mut c = claim("h/a", "2026-12-13T10:00:00Z", None);
        if let FlowRecord::Commitment(commitment) = &mut c {
            commitment
                .resource_spec
                .classified_as
                .push(format!("{}sealed-elsewhere", stations::WORDING_SLOT));
            assert!(commitment.satisfies.contains(&intent));
        }
        append(b, c);
    });
    let declared: BTreeMap<String, String> =
        [("h/a".to_string(), "current-here".to_string())].into();
    let readings = readings_with(&records, &declared, &cache, &|_| true, Some(REPO));
    assert!(readings[0].bound);
    assert!(!readings[0].complete_claim);
    let matching = [("h/a".to_string(), "sealed-elsewhere".to_string())].into();
    let current = readings_with(&records, &matching, &cache, &|_| true, Some(REPO));
    assert!(current[0].complete_claim);
    assert_eq!(current[0].recorded_state, Some("claimed"));
    assert_eq!(readings[0].recorded_state, None);
    assert!(current[0].provider.is_some());
    assert!(!readings[0].claimed, "{:?}", readings[0].lines);
    assert!(readings[0]
        .lines
        .iter()
        .any(|l| l.contains("against other wording")));
}

/// Final review of 92d865561d: a retry after a failed directory sync syncs again before it
/// returns the set to sign, even though the first attempt's rename already listed the incarnation.
#[test]
fn a_retry_after_a_failed_directory_sync_syncs_again_before_signing() {
    let dir = tempfile::tempdir().unwrap();
    FAIL_DIRECTORY_SYNC.with(|fail| fail.set(true));
    let first = record_served_store(dir.path(), REPO, "chain", "bafy-store");
    assert!(first.is_err(), "the failed sync is returned");
    let listed = std::fs::read_to_string(dir.path().join(SERVED_STORES)).unwrap();
    assert!(listed.contains("bafy-store"), "the rename had landed");
    let retry = record_served_store(dir.path(), REPO, "chain", "bafy-store");
    assert!(
        retry.unwrap_err().to_string().contains("not durable"),
        "a listed incarnation is synced again, so the retry fails while the sync fails"
    );
    FAIL_DIRECTORY_SYNC.with(|fail| fail.set(false));
    assert_eq!(
        record_served_store(dir.path(), REPO, "chain", "bafy-store").unwrap(),
        vec!["bafy-store".to_string()]
    );
}

#[test]
fn expiry_reconnect_and_two_simultaneous_contacts_do_not_change_local_evidence() {
    let mut all = Vec::new();
    let mut bindings = BindingCache::default();
    for n in 1..=2 {
        let (records, cache, _) = crossed_with_nonce([n; 16], |b| {
            let mut record = claim("h/a", "2026-12-13T10:00:00Z", None);
            if let FlowRecord::Commitment(c) = &mut record {
                c.resource_spec
                    .classified_as
                    .push(format!("{}same", stations::WORDING_SLOT));
            }
            append(b, record);
        });
        all.extend(records);
        bindings.devices.extend(cache.devices);
    }
    let declared = [("h/a".into(), "same".into())].into();
    let rows = readings_with(&all, &declared, &bindings, &|_| true, Some(REPO));
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.bound && row.complete_claim));
    assert_ne!(rows[0].store, rows[1].store);
    assert!(rows
        .iter()
        .all(|row| row.served_by.len() == 1 && row.recorded_state == Some("claimed")));
    assert_eq!(claimed_elsewhere(&rows)["h/a"].split(", ").count(), 2);
    assert!(observed_recently(109, 100_000, 10));
    assert!(!observed_recently(110, 100_000, 10));
    assert!(!observed_recently(99, 100_000, 10));
    assert!(observed_recently(111, 111_000, 10));
    assert!(local_records(all).is_empty());
}

#[test]
fn a_remote_miss_needs_every_report_from_the_announcing_device() {
    use crate::flow::misses::{requests_with, Landing, Reports};
    let (records, cache, did) = crossed(|root| {
        five_kinds(root, "approved");
    });
    let report = records
        .iter()
        .find_map(|(_, record)| {
            let FlowRecord::Event(event) = record else {
                return None;
            };
            let entry = Crossed::from(event)?;
            (entry.kind == "fulfil").then_some(entry.record.to_string())
        })
        .unwrap();
    let read = |writer: &str, references: Vec<String>| {
        let mut slots = vec![
            "measure:dev-landing@1".into(),
            "reason:misses".into(),
            "env:change=fixture".into(),
            "env:ref=refs/heads/self/work".into(),
            format!("env:commit={}", "a".repeat(40)),
            "env:miss=eprfs=closure".into(),
            format!("via:{writer}"),
        ];
        slots.extend(
            references
                .into_iter()
                .map(|v| format!("env:station_fulfillments={v}")),
        );
        let miss = note("test:miss", &scope(), &slots, "2026-12-13T10:03:00Z");
        let rows = requests_with(
            &[(miss.cid().unwrap(), miss)],
            &|_| true,
            None,
            &|_| Landing::Unknown,
            100,
            || {
                let mut reports = Reports::default();
                visit_chains(
                    &records,
                    &[("h/a".into(), String::new())].into(),
                    &cache,
                    &|_| true,
                    Some(REPO),
                    &mut |address, chain| collect_reports(&mut reports, address, chain),
                );
                reports
            },
        );
        assert!(rows[0].pending);
        rows[0].stations.clone()
    };
    let valid = read(&did, vec![report.clone()]);
    assert_eq!(valid[0].address, "h/a");
    assert_eq!(valid[0].commit_basis, "announcer");
    assert_eq!(valid[0].fulfillment, report);
    assert!(read("did:key:other", vec![report.clone()]).is_empty());
    assert!(read(&did, vec![report.clone(), report.clone()]).is_empty());
    let mut mixed = [report, scope().to_string()];
    mixed.sort();
    assert!(read(&did, vec![mixed.join(",")]).is_empty());
}

// --- Review-crosses S1: attributed envelopes (`station-record@2`) ---------------------------------

/// The attribution a seat acting across devices writes on its note: its registered claim, its
/// session and the independence criterion it states.
fn attributed(extra: &[String]) -> Vec<String> {
    let mut slots: Vec<String> = extra.to_vec();
    slots.extend([
        format!(
            "actor-claim:{}",
            atom_cid(&"reviewer claim".to_string()).unwrap()
        ),
        "session:01a2996b-e370-7ae0-b034-7ead22a8b82f".into(),
        "independence:device@1".into(),
    ]);
    slots
}

/// An acceptance note across devices with every link an acceptance carries, at realistic lengths.
fn attributed_acceptance(on: &Cid) -> FlowRecord {
    let cid = |text: &str| atom_cid(&text.to_string()).unwrap();
    note(
        "run:verdict",
        on,
        &attributed(&[
            "purpose:acceptance".into(),
            "verdict:approved".into(),
            "reason:used it against its intent and it holds".into(),
            format!("appointment:{}", cid("appointment")),
            format!("fulfillment:{}", cid("fulfillment")),
            format!("review:{}", cid("review")),
            "report-path:genesis/local-dev/review-crosses/task-Review-crosses-acceptance-report.json"
                .into(),
            format!("report-cid:{}", cid("report")),
            format!("scope-cid:{}", scope()),
            format!("supersedes:{}", cid("earlier acceptance")),
            "steward:human:matthew".into(),
        ]),
        "2026-12-21T18:00:00Z",
    )
}

#[test]
fn an_attributed_note_crosses_as_v2_and_every_v1_envelope_keeps_its_bytes() {
    let b = incarnated();
    let c = five_kinds(b.path(), "approved");
    repair(b.path(), Mode::Write, &[]);
    let before: Vec<(Cid, FlowEvent)> = envelopes(b.path());
    assert!(before
        .iter()
        .all(|(_, e)| slot(&e.classified_as, "measure:") == Some(MEASURE)));
    // A local seat appointing a seat of another device: its note states the criterion.
    append(
        b.path(),
        note(
            "run:ruling",
            &c,
            &attributed(&[format!(
                "appoint:{}",
                atom_cid(&"acceptor claim".to_string()).unwrap()
            )]),
            "2026-12-13T10:05:00Z",
        ),
    );
    let done = repair(b.path(), Mode::Write, &[]);
    assert_eq!((done.appended, done.divergent), (1, 0), "{done:?}");
    let after = envelopes(b.path());
    assert_eq!(
        &after[..before.len()],
        &before[..],
        "@1 bytes and CIDs hold"
    );
    let (_, v2) = after.last().unwrap();
    validate(v2).expect("the attributed envelope holds its schema");
    assert_eq!(slot(&v2.classified_as, "measure:"), Some(MEASURE_V2));
    assert_eq!(slot(&v2.classified_as, "reason:"), Some("appoint"));
    assert_eq!(slot(&v2.classified_as, "independence:"), Some("device@1"));
    assert!(slot(&v2.classified_as, "appoint:").is_some());
    // It chains after the station's @1 records, and a second pass derives the same bytes.
    assert_eq!(
        cid_slot(&v2.classified_as, "prev:"),
        Some(before.last().unwrap().0)
    );
    let again = repair(b.path(), Mode::Write, &[]);
    assert_eq!((again.appended, again.divergent), (0, 0), "{again:?}");
    // A note stating a criterion without its claim and session never crosses.
    append(
        b.path(),
        note(
            "run:verdict",
            &c,
            &["verdict:approved".into(), "independence:device@1".into()],
            "2026-12-13T10:06:00Z",
        ),
    );
    assert_eq!(repair(b.path(), Mode::Write, &[]).appended, 0);
}

#[test]
fn a_seat_on_a_crossed_claim_crosses_back_attributed_and_joins_no_chain_there() {
    // X claims and fulfils; Y holds X's envelopes as its fold left them.
    let x = incarnated();
    let c = append(x.path(), claim("h/a", "2026-12-13T10:00:00Z", None));
    append(x.path(), fulfil(&c, "2026-12-13T10:01:00Z"));
    repair(x.path(), Mode::Write, &[]);
    let y = checkout();
    ensure_crossings(
        y.path(),
        "did:key:z6MkDeviceY",
        Mode::Write,
        &mut |_| Ok(BTreeSet::new()),
        || [9; 16],
    )
    .unwrap();
    for (_, record) in folded(x.path(), "did:key:z6MkDeviceX") {
        append(y.path(), record);
    }
    // Y's seat reviews and accepts X's commitment; an unattributed note on it crosses nothing.
    append(
        y.path(),
        note(
            "run:verdict",
            &c,
            &["verdict:approved".into()],
            "2026-12-21T17:59:00Z",
        ),
    );
    append(
        y.path(),
        note(
            "run:verdict",
            &c,
            &attributed(&[
                "verdict:approved".into(),
                "reason:technical review passed".into(),
            ]),
            "2026-12-21T17:59:30Z",
        ),
    );
    append(y.path(), attributed_acceptance(&c));
    let done = ensure_crossings(
        y.path(),
        "did:key:z6MkDeviceY",
        Mode::Write,
        &mut |_| Ok(BTreeSet::new()),
        || [9; 16],
    )
    .unwrap();
    assert_eq!(done.appended, 2, "{done:?}");
    let own: Vec<FlowEvent> = envelopes(y.path())
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| !is_folded(e))
        .collect();
    let kinds: Vec<_> = own
        .iter()
        .map(|e| {
            validate(e).expect("valid");
            let bytes = serde_json::to_vec(e).unwrap().len();
            assert!(bytes <= MAX_EVENT_BYTES, "{bytes} bytes");
            assert_eq!(slot(&e.classified_as, "measure:"), Some(MEASURE_V2));
            assert_eq!(cid_slot(&e.classified_as, "commitment:"), Some(c));
            assert_eq!(slot(&e.classified_as, "address:"), Some("h/a"));
            slot(&e.classified_as, "reason:").unwrap().to_string()
        })
        .collect();
    assert_eq!(kinds, ["verdict", "accept"]);
    assert!(
        slot(&own[1].classified_as, "report-path:").is_some()
            && slot(&own[1].classified_as, "steward:") == Some("human:matthew"),
        "{:?}",
        own[1].classified_as
    );
    // A third device reads Y's chain: nothing claimed there, nothing unjoined.
    let key = device_key(y.path(), "y");
    let a = checkout();
    let signed = statement(&key, REPO, vec![done.incarnation.clone().unwrap()]);
    cache_statement(a.path(), &key.did_key(), 1, "r1", &signed.to_bytes(), None).unwrap();
    let third: Vec<(Cid, FlowRecord)> = own
        .iter()
        .map(|e| {
            let mut e = e.clone();
            e.classified_as.push(format!("via:{}", key.did_key()));
            let r = FlowRecord::Event(e);
            (r.cid().unwrap(), r)
        })
        .collect();
    let rows = read(&third, &BindingCache::load(a.path()), true);
    let y_rows: Vec<_> = rows
        .iter()
        .filter(|r| r.served_by == [key.did_key()])
        .collect();
    assert_eq!(y_rows.len(), 1, "{rows:?}");
    assert_eq!(y_rows[0].recorded_state, None);
    assert!(y_rows[0].lines.is_empty(), "{:?}", y_rows[0].lines);
}

#[test]
fn the_v2_validator_refuses_every_departure_from_its_schema() {
    let y = incarnated();
    let c = five_kinds(y.path(), "approved");
    append(y.path(), attributed_acceptance(&c));
    repair(y.path(), Mode::Write, &[]);
    let good = envelopes(y.path()).pop().unwrap().1;
    validate(&good).expect("the original passes");
    let edit = |f: &dyn Fn(&mut Vec<String>)| {
        let mut e = good.clone();
        f(&mut e.classified_as);
        e
    };
    let drop =
        |prefix: &'static str| move |s: &mut Vec<String>| s.retain(|v| !v.starts_with(prefix));
    let cases: Vec<(&str, FlowEvent)> = vec![
        ("no session", edit(&drop("session:"))),
        ("no actor claim", edit(&drop("actor-claim:"))),
        ("no criterion", edit(&drop("independence:"))),
        (
            "acceptance without its report pin",
            edit(&drop("report-cid:")),
        ),
        ("acceptance without its scope", edit(&drop("scope-cid:"))),
        (
            "acceptance naming an appointee",
            edit(&|s: &mut Vec<String>| s.push(format!("appoint:{c}"))),
        ),
        (
            "an empty session",
            edit(&|s: &mut Vec<String>| {
                s.retain(|v| !v.starts_with("session:"));
                s.push("session: ".into());
            }),
        ),
        (
            "a claim kind attributed",
            edit(&|s: &mut Vec<String>| {
                for v in s.iter_mut() {
                    if v.starts_with("reason:") {
                        *v = "reason:claim".into();
                    }
                }
            }),
        ),
        (
            "@1 carrying attribution",
            edit(&|s: &mut Vec<String>| {
                for v in s.iter_mut() {
                    if v.starts_with("measure:") {
                        *v = format!("measure:{MEASURE}");
                    }
                }
            }),
        ),
        (
            "an actor claim that is no CID",
            edit(&|s: &mut Vec<String>| {
                s.retain(|v| !v.starts_with("actor-claim:"));
                s.push("actor-claim:agent:reviewer".into());
            }),
        ),
    ];
    for (why, event) in cases {
        assert!(validate(&event).is_err(), "{why} admitted");
    }
}

// --- Review-crosses S3/S4: the home device reads what admitted siblings recorded ----------------

/// Home device A holds a claim on `h/a` and its fulfilment; sibling B folded them, then its seat
/// reviewed, (optionally appointed itself) and accepted. Returns A's raw ledger with B's own
/// envelopes folded in, A's binding cache with B's statement (listing `extra` stores too), the
/// commitment, and B's device did.
struct HomeAndSibling {
    a: tempfile::TempDir,
    commitment: Cid,
    b_envelopes: Vec<(Cid, FlowRecord)>,
    did: String,
    key: DeviceKey,
    b_store: String,
}

fn home_and_sibling() -> HomeAndSibling {
    let a = incarnated();
    let c = append(a.path(), claim("h/a", "2026-12-13T10:00:00Z", None));
    append(a.path(), fulfil(&c, "2026-12-13T10:01:00Z"));
    repair(a.path(), Mode::Write, &[]);
    let b = checkout();
    let done = ensure_crossings(
        b.path(),
        "did:key:z6MkDeviceB",
        Mode::Write,
        &mut |_| Ok(BTreeSet::new()),
        || [9; 16],
    )
    .unwrap();
    for (_, record) in folded(a.path(), "did:key:z6MkDeviceA") {
        append(b.path(), record);
    }
    append(
        b.path(),
        note(
            "run:verdict",
            &c,
            &attributed(&["verdict:approved".into()]),
            "2026-12-21T17:59:30Z",
        ),
    );
    append(b.path(), attributed_acceptance(&c));
    repair(b.path(), Mode::Write, &[]);
    let key = device_key(b.path(), "b");
    let did = key.did_key();
    let b_envelopes = envelopes(b.path())
        .into_iter()
        .filter(|(_, e)| !is_folded(e))
        .map(|(_, mut e)| {
            e.classified_as.push(format!("via:{did}"));
            let record = FlowRecord::Event(e);
            (record.cid().unwrap(), record)
        })
        .collect();
    HomeAndSibling {
        a,
        commitment: c,
        b_envelopes,
        did,
        key,
        b_store: done.incarnation.unwrap(),
    }
}

impl HomeAndSibling {
    fn read(
        &self,
        envelopes: &[(Cid, FlowRecord)],
        stores: Vec<String>,
        admitted: bool,
        extra: &[FlowRecord],
    ) -> household::Household {
        for record in extra {
            append(self.a.path(), record.clone());
        }
        let mut raw = records(self.a.path());
        raw.extend(envelopes.iter().cloned());
        let signed = statement(&self.key, REPO, stores);
        let cache = self.a.path().join(BINDING_CACHE_REL);
        let _ = std::fs::remove_file(&cache);
        cache_statement(self.a.path(), &self.did, 1, "r1", &signed.to_bytes(), None).unwrap();
        let declared = intent_for("h", "a").unwrap().0;
        household::Household::from_records(
            &raw,
            &BindingCache::load(self.a.path()),
            &|_| admitted,
            Some(REPO),
            &|intent| *intent == declared,
        )
    }

    fn lines(&self, household: &household::Household) -> String {
        household.lines(&self.commitment).join("\n")
    }
}

#[test]
fn a_bound_sibling_review_and_acceptance_count_on_the_home_commitment() {
    let fx = home_and_sibling();
    let read = fx.read(&fx.b_envelopes, vec![fx.b_store.clone()], true, &[]);
    let events = read.events(&fx.commitment);
    assert_eq!(events.len(), 2, "{}", fx.lines(&read));
    assert!(fx.lines(&read).contains("counted (independence device@1)"));
    // Each counted record is the note its author recorded, keyed by its origin CID.
    for (cid, record) in events {
        let FlowRecord::Event(e) = record else {
            panic!()
        };
        assert_eq!(e.resource, fx.commitment);
        assert!(slot(&e.classified_as, "via:") == Some(fx.did.as_str()));
        assert!(fx
            .b_envelopes
            .iter()
            .any(|(_, r)| matches!(r, FlowRecord::Event(env)
                if cid_slot(&env.classified_as, "record:") == Some(*cid))));
    }
    let claim = attributed(&[])[0]
        .strip_prefix("actor-claim:")
        .unwrap()
        .parse::<Cid>()
        .unwrap();
    let actor = read.actor(&claim).expect("the seat's claim is known");
    assert_eq!(actor.device, fx.did);
    assert_eq!(actor.session, "01a2996b-e370-7ae0-b034-7ead22a8b82f");
}

#[test]
fn nothing_counts_from_an_unadmitted_or_unbound_sender() {
    let fx = home_and_sibling();
    // Not admitted now (revoked, or never bound): nothing counts, each record says why.
    let read = fx.read(&fx.b_envelopes, vec![fx.b_store.clone()], false, &[]);
    assert!(read.events(&fx.commitment).is_empty());
    assert!(
        fx.lines(&read).contains("not admitted"),
        "{}",
        fx.lines(&read)
    );
    // A statement that does not list the record's store.
    let read = fx.read(&fx.b_envelopes, vec!["other".into()], true, &[]);
    assert!(read.events(&fx.commitment).is_empty());
    assert!(fx.lines(&read).contains("not in its device's statement"));
}

#[test]
fn a_reviewer_whose_statement_lists_the_home_store_is_not_another_device() {
    let fx = home_and_sibling();
    let home = incarnation_of(&records(fx.a.path())).unwrap().1.to_string();
    let read = fx.read(&fx.b_envelopes, vec![fx.b_store.clone(), home], true, &[]);
    assert!(read.events(&fx.commitment).is_empty());
    assert!(fx.lines(&read).contains("also lists this device's store"));
}

#[test]
fn a_missing_record_leaves_the_rest_unknown_and_a_fork_is_contested() {
    let fx = home_and_sibling();
    // The review never crossed: the acceptance past the gap is unknown, never counted.
    let gap: Vec<_> = fx.b_envelopes[1..].to_vec();
    let read = fx.read(&gap, vec![fx.b_store.clone()], true, &[]);
    assert!(read.events(&fx.commitment).is_empty());
    assert!(fx.lines(&read).contains("unknown:"), "{}", fx.lines(&read));
    // A second root beside the first: the chain is contested and nothing in it counts.
    let FlowRecord::Event(mut fork) = fx.b_envelopes[0].1.clone() else {
        panic!()
    };
    fork.occurred_at = "2026-12-21T17:59:31Z".into();
    let fork = FlowRecord::Event(fork);
    let mut forked = fx.b_envelopes.clone();
    forked.push((fork.cid().unwrap(), fork));
    let read = fx.read(&forked, vec![fx.b_store.clone()], true, &[]);
    assert!(read.events(&fx.commitment).is_empty());
    assert!(fx.lines(&read).contains("contested"));
}

#[test]
fn a_superseded_commitment_counts_nothing_from_a_sibling() {
    let fx = home_and_sibling();
    let newer = claim("h/a", "2026-12-21T18:30:00Z", Some(&fx.commitment));
    let read = fx.read(&fx.b_envelopes, vec![fx.b_store.clone()], true, &[newer]);
    assert!(read.events(&fx.commitment).is_empty());
    assert!(fx.lines(&read).contains("superseded here"));
}

#[test]
fn another_criterion_than_the_one_in_force_does_not_count() {
    let fx = home_and_sibling();
    // B's records re-derived as if they stated another criterion: the validator still holds them,
    // and the reader refuses them by name.
    let restated: Vec<(Cid, FlowRecord)> = fx
        .b_envelopes
        .iter()
        .map(|(_, r)| {
            let FlowRecord::Event(mut e) = r.clone() else {
                panic!()
            };
            for s in e.classified_as.iter_mut() {
                if s.starts_with("independence:") {
                    *s = "independence:steward@1".into();
                }
            }
            let r = FlowRecord::Event(e);
            (r.cid().unwrap(), r)
        })
        .collect();
    let read = fx.read(&restated, vec![fx.b_store.clone()], true, &[]);
    assert!(read.events(&fx.commitment).is_empty());
    assert!(fx.lines(&read).contains("criterion in force is `device@1`"));
}

// --- Review-crosses rework 1 (review of eaaa1163b570) -------------------------------------------

/// A sibling store, incarnated, with its device key and its store incarnation.
fn sibling(name: &str, nonce: [u8; 16]) -> (tempfile::TempDir, DeviceKey, String) {
    let dir = checkout();
    let done = ensure_crossings(
        dir.path(),
        &format!("did:key:z6MkDevice{name}"),
        Mode::Write,
        &mut |_| Ok(BTreeSet::new()),
        || nonce,
    )
    .unwrap();
    let key = device_key(dir.path(), name);
    (dir, key, done.incarnation.unwrap())
}

/// A store's own envelopes as another device's fold appends them (`via:` the sender).
fn own_folded(root: &Path, did: &str) -> Vec<(Cid, FlowRecord)> {
    envelopes(root)
        .into_iter()
        .filter(|(_, e)| !is_folded(e))
        .map(|(_, mut e)| {
            e.classified_as.push(format!("via:{did}"));
            let record = FlowRecord::Event(e);
            (record.cid().unwrap(), record)
        })
        .collect()
}

/// Append to `to` the folded envelopes it does not hold yet, in order, as a fold would.
fn fold_into(to: &Path, from: &[(Cid, FlowRecord)]) {
    let held: std::collections::HashSet<Cid> = records(to).into_iter().map(|(c, _)| c).collect();
    for (cid, record) in from {
        if !held.contains(cid) {
            append(to, record.clone());
        }
    }
}

/// The `evidence:` slot of the envelope `root`'s own store crossed for `record`.
fn crossed_evidence(root: &Path, record: &Cid) -> Option<Cid> {
    envelopes(root)
        .into_iter()
        .find(|(_, e)| !is_folded(e) && cid_slot(&e.classified_as, "record:") == Some(*record))
        .map(|(_, e)| cid_slot(&e.classified_as, "evidence:"))
        .expect("the record crossed")
}

/// Evidence resources that hold only a household: no actor store, no files. What a home replay
/// reads when the links' own checks are not the question.
struct Captured(std::rc::Rc<household::Household>);

impl super::super::acceptance::EvidenceResources for Captured {
    fn read_text(&self, path: &str) -> crate::flow::FlowResult<String> {
        Err(crate::flow::FlowError::Unavailable(format!(
            "not captured: {path}"
        )))
    }
    fn actor_identity(&self, id: &Cid) -> crate::flow::FlowResult<String> {
        Err(crate::flow::FlowError::Unavailable(format!(
            "not captured: {id}"
        )))
    }
    fn household(&self) -> Option<std::rc::Rc<household::Household>> {
        Some(std::rc::Rc::clone(&self.0))
    }
}

/// Home device A's evidence for `commitment`, with each sibling's own envelopes folded in and its
/// statement (listing its store) cached.
/// A sibling as the home device reads it: its key, its store, and what has folded from it.
type SiblingRead<'a> = (&'a DeviceKey, &'a str, Vec<(Cid, FlowRecord)>);

fn home_evidence(
    a: &Path,
    commitment: &Cid,
    siblings: &[SiblingRead<'_>],
) -> super::super::reconciliation::CommitmentEvidence {
    let local = records(a);
    let mut raw = local.clone();
    let _ = std::fs::remove_file(a.join(BINDING_CACHE_REL));
    for (key, store, folded) in siblings {
        raw.extend(folded.iter().cloned());
        let signed = statement(key, REPO, vec![store.to_string()]);
        cache_statement(a, &key.did_key(), 1, "r1", &signed.to_bytes(), None).unwrap();
    }
    let declared = intent_for("h", "a").unwrap().0;
    let household = household::Household::from_records(
        &raw,
        &BindingCache::load(a),
        &|_| true,
        Some(REPO),
        &|intent| *intent == declared,
    );
    let Some(FlowRecord::Commitment(promise)) = local
        .iter()
        .find(|(cid, _)| cid == commitment)
        .map(|(_, r)| r.clone())
    else {
        panic!("no commitment {commitment}")
    };
    super::super::reconciliation::commitment_evidence(
        &Captured(std::rc::Rc::new(household)),
        commitment,
        &promise,
        &local_records(local),
        Vec::new(),
    )
}

fn subsequent(evidence: &super::super::reconciliation::CommitmentEvidence, record: &Cid) -> bool {
    let line = format!("subsequent evidence requires revalidation: {record}");
    evidence.issues.contains(&line)
}

#[cfg(feature = "peer")]
#[test]
fn a_seat_act_on_a_crossed_claim_is_an_appended_station_record_at_once() {
    // E1: the after-verb detector reads the raw ledger, so a seat's act on another device's claim
    // is seen as a station record the moment it is recorded, not at some later repair.
    let x = incarnated();
    let c = append(x.path(), claim("h/a", "2026-12-13T10:00:00Z", None));
    append(x.path(), fulfil(&c, "2026-12-13T10:01:00Z"));
    repair(x.path(), Mode::Write, &[]);
    let (y, _, _) = sibling("Y", [9; 16]);
    fold_into(y.path(), &own_folded(x.path(), "did:key:z6MkDeviceX"));
    // An unattributed note on the crossed claim is no station record here.
    let before = ledger_len(y.path());
    append(
        y.path(),
        note(
            "run:verdict",
            &c,
            &["verdict:approved".into()],
            "2026-12-21T17:59:00Z",
        ),
    );
    assert!(!appended_station_record(y.path(), before));
    for slots in [
        attributed(&["verdict:approved".into()]),
        attributed(&[format!(
            "appoint:{}",
            atom_cid(&"acceptor claim".to_string()).unwrap()
        )]),
    ] {
        let tag = if slots.iter().any(|s| s.starts_with("appoint:")) {
            "run:ruling"
        } else {
            "run:verdict"
        };
        let before = ledger_len(y.path());
        append(y.path(), note(tag, &c, &slots, "2026-12-21T17:59:30Z"));
        assert!(appended_station_record(y.path(), before), "{slots:?}");
    }
    let before = ledger_len(y.path());
    append(y.path(), attributed_acceptance(&c));
    assert!(appended_station_record(y.path(), before));
    // The local view leaves the folded claim out, so a reader over it sees none of these: the
    // cause of E1.
    let mut reader = Reader::default();
    assert!(local_records(records(y.path()))
        .iter()
        .all(|(cid, record)| reader.read(cid, record).is_none()));
}

/// `slots` with the fulfilment a seat judged pinned, as `epr flow note` records it on another
/// device's commitment.
fn judging(fulfilment: &Cid, extra: &[String]) -> Vec<String> {
    let mut slots = extra.to_vec();
    slots.push(format!("{JUDGED_SLOT}{fulfilment}"));
    attributed(&slots)
}

#[test]
fn a_crossed_verdict_carries_the_pin_its_note_was_recorded_with() {
    // E2, the emitter (review of 627ffe224a07): a verdict or appointment on another device's claim
    // crosses with `evidence:` naming the fulfilment its note was pinned to, and nothing else. A
    // note without the pin crosses with none; what has folded since never moves it, and a later
    // repair derives the same bytes.
    let a = incarnated();
    let c = append(a.path(), claim("h/a", "2026-12-13T10:00:00Z", None));
    let f1 = append(a.path(), fulfil(&c, "2026-12-13T10:01:00Z"));
    repair(a.path(), Mode::Write, &[]);
    let (b, _, _) = sibling("B", [9; 16]);
    let a_did = "did:key:z6MkDeviceA";
    fold_into(b.path(), &own_folded(a.path(), a_did));
    let unpinned = append(
        b.path(),
        note(
            "run:verdict",
            &c,
            &attributed(&["verdict:changes-requested".into()]),
            "2026-12-13T10:01:30Z",
        ),
    );
    let on_f1 = append(
        b.path(),
        note(
            "run:verdict",
            &c,
            &judging(&f1, &["verdict:changes-requested".into()]),
            "2026-12-13T10:02:00Z",
        ),
    );
    let f2 = append(a.path(), fulfil(&c, "2026-12-13T10:03:00Z"));
    repair(a.path(), Mode::Write, &[]);
    fold_into(b.path(), &own_folded(a.path(), a_did));
    let appoint = append(
        b.path(),
        note(
            "run:ruling",
            &c,
            &judging(
                &f2,
                &[format!(
                    "appoint:{}",
                    atom_cid(&"acceptor claim".to_string()).unwrap()
                )],
            ),
            "2026-12-13T10:04:00Z",
        ),
    );
    let done = repair(b.path(), Mode::Write, &[]);
    assert_eq!((done.appended, done.divergent), (3, 0), "{done:?}");
    assert_eq!(crossed_evidence(b.path(), &unpinned), None);
    assert_eq!(crossed_evidence(b.path(), &on_f1), Some(f1));
    assert_eq!(crossed_evidence(b.path(), &appoint), Some(f2));
    for (_, e) in envelopes(b.path()).iter().filter(|(_, e)| !is_folded(e)) {
        validate(e).expect("each attributed envelope holds its schema");
    }
    // A third fulfilment folds; a later repair derives the same bytes and the same pins.
    append(a.path(), fulfil(&c, "2026-12-13T10:05:00Z"));
    repair(a.path(), Mode::Write, &[]);
    fold_into(b.path(), &own_folded(a.path(), a_did));
    let again = repair(b.path(), Mode::Write, &[]);
    assert_eq!((again.appended, again.divergent), (0, 0), "{again:?}");
    assert_eq!(crossed_evidence(b.path(), &on_f1), Some(f1));
    assert_eq!(crossed_evidence(b.path(), &appoint), Some(f2));
}

#[test]
fn a_crossed_red_on_an_earlier_fulfilment_does_not_outlive_a_later_acceptance() {
    // E2, the home replay. B and C each request changes on F1; A produces F2; B approves and
    // accepts F2. Neither F1 red is later than B's acceptance. Then genuine later reds: C's on
    // F2 (another chain, same fulfilment: order unknown), B's after its own acceptance, and a
    // local one after F2 each still require revalidation.
    let a = incarnated();
    let c = append(a.path(), claim("h/a", "2026-12-13T10:00:00Z", None));
    let f1 = append(a.path(), fulfil(&c, "2026-12-13T10:01:00Z"));
    repair(a.path(), Mode::Write, &[]);
    let (b, b_key, b_store) = sibling("B", [9; 16]);
    let (cc, c_key, c_store) = sibling("C", [11; 16]);
    let a_did = "did:key:z6MkDeviceA";
    let sync = |a: &Path| {
        for s in [b.path(), cc.path()] {
            fold_into(s, &own_folded(a, a_did));
        }
    };
    sync(a.path());
    let red = |dir: &Path, judged: &Cid, at: &str| {
        let cid = append(
            dir,
            note(
                "run:verdict",
                &c,
                &judging(judged, &["verdict:changes-requested".into()]),
                at,
            ),
        );
        repair(dir, Mode::Write, &[]);
        cid
    };
    let b_red_f1 = red(b.path(), &f1, "2026-12-13T10:02:00Z");
    let c_red_f1 = red(cc.path(), &f1, "2026-12-13T10:02:30Z");
    let f2 = append(a.path(), fulfil(&c, "2026-12-13T10:03:00Z"));
    repair(a.path(), Mode::Write, &[]);
    sync(a.path());
    let approve = append(
        b.path(),
        note(
            "run:verdict",
            &c,
            &judging(&f2, &["verdict:approved".into()]),
            "2026-12-13T10:04:00Z",
        ),
    );
    let cid = |text: &str| atom_cid(&text.to_string()).unwrap();
    let accept = append(
        b.path(),
        note(
            "run:verdict",
            &c,
            &attributed(&[
                "purpose:acceptance".into(),
                "verdict:approved".into(),
                format!("appointment:{}", cid("appointment")),
                format!("fulfillment:{f2}"),
                format!("review:{approve}"),
                "report-path:reports/a.json".into(),
                format!("report-cid:{}", cid("report")),
                format!("scope-cid:{}", scope()),
            ]),
            "2026-12-13T10:05:00Z",
        ),
    );
    repair(b.path(), Mode::Write, &[]);
    let b_only = || {
        [(
            &b_key,
            b_store.as_str(),
            own_folded(b.path(), &b_key.did_key()),
        )]
    };
    let both = || {
        [
            (
                &b_key,
                b_store.as_str(),
                own_folded(b.path(), &b_key.did_key()),
            ),
            (
                &c_key,
                c_store.as_str(),
                own_folded(cc.path(), &c_key.did_key()),
            ),
        ]
    };
    let read = home_evidence(a.path(), &c, &both());
    assert!(
        read.acceptance_records.contains(&accept.to_string()),
        "{read:?}"
    );
    for counted in [&b_red_f1, &c_red_f1, &approve] {
        assert!(
            read.technical_reviews.contains(&counted.to_string()),
            "{read:?}"
        );
    }
    assert!(!subsequent(&read, &b_red_f1), "{:?}", read.issues);
    assert!(!subsequent(&read, &c_red_f1), "{:?}", read.issues);
    assert!(
        !read
            .issues
            .iter()
            .any(|i| i.starts_with("subsequent evidence")),
        "{:?}",
        read.issues
    );

    // C requests changes on F2: unordered against B's acceptance of F2, so it counts.
    let c_red_f2 = red(cc.path(), &f2, "2026-12-13T10:06:00Z");
    let read = home_evidence(a.path(), &c, &both());
    assert!(subsequent(&read, &c_red_f2), "{:?}", read.issues);
    assert!(!subsequent(&read, &c_red_f1), "{:?}", read.issues);

    // B requests changes after its own acceptance: later in B's chain.
    let b_red_after = red(b.path(), &f2, "2026-12-13T10:07:00Z");
    let read = home_evidence(a.path(), &c, &b_only());
    assert!(subsequent(&read, &b_red_after), "{:?}", read.issues);
    assert!(!subsequent(&read, &b_red_f1), "{:?}", read.issues);

    // A's own red after F2 is later than an acceptance of F2.
    let local_red = append(
        a.path(),
        note(
            "run:verdict",
            &c,
            &["verdict:changes-requested".into()],
            "2026-12-13T10:08:00Z",
        ),
    );
    let read = home_evidence(a.path(), &c, &b_only());
    assert!(subsequent(&read, &local_red), "{:?}", read.issues);
}

#[test]
fn a_red_pinned_by_chain_order_counts_whatever_order_its_device_folded_in() {
    // E2 (review of 627ffe224a07): C folds A's records as claim, F2, F1 for A's chain
    // claim -> F1 -> F2. The pin `epr flow note` records is the household's current fulfilment,
    // read in chain order: F2, not the last to arrive. C's red on F2 then counts on A against B's
    // acceptance of F2, and a later repair on C emits the same pin.
    let (a, a_key, a_store) = sibling("A", [7; 16]);
    let c = append(a.path(), claim("h/a", "2026-12-13T10:00:00Z", None));
    let f1 = append(a.path(), fulfil(&c, "2026-12-13T10:01:00Z"));
    let f2 = append(a.path(), fulfil(&c, "2026-12-13T10:03:00Z"));
    repair(a.path(), Mode::Write, &[]);
    let (b, b_key, b_store) = sibling("B", [9; 16]);
    let (cc, c_key, c_store) = sibling("C", [11; 16]);
    let a_did = a_key.did_key();
    let mut arriving = own_folded(a.path(), &a_did);
    let at = |records: &[(Cid, FlowRecord)], fulfilment: &Cid| {
        records
            .iter()
            .position(|(_, r)| {
                matches!(r, FlowRecord::Event(e)
                    if cid_slot(&e.classified_as, "record:") == Some(*fulfilment))
            })
            .unwrap()
    };
    let (i1, i2) = (at(&arriving, &f1), at(&arriving, &f2));
    assert!(i1 < i2);
    arriving.swap(i1, i2);
    fold_into(cc.path(), &arriving);
    let order: Vec<Cid> = records(cc.path())
        .iter()
        .filter_map(|(_, r)| match r {
            FlowRecord::Event(e) if is_folded(e) => cid_slot(&e.classified_as, "record:"),
            _ => None,
        })
        .filter(|r| *r == f1 || *r == f2)
        .collect();
    assert_eq!(order, [f2, f1], "C folded F2 before F1");
    fold_into(b.path(), &own_folded(a.path(), &a_did));
    // The pin, as each device's household reads it: what `epr flow note` writes on its note.
    let declared = intent_for("h", "a").unwrap().0;
    let pin_on = |dir: &Path| {
        let signed = statement(&a_key, REPO, vec![a_store.clone()]);
        cache_statement(dir, &a_did, 1, "r1", &signed.to_bytes(), None).unwrap();
        household::Household::from_records(
            &records(dir),
            &BindingCache::load(dir),
            &|_| true,
            Some(REPO),
            &|intent| *intent == declared,
        )
        .commitment(&c)
        .map(|target| target.fulfilment)
    };
    assert_eq!(pin_on(cc.path()), Some(f2));
    assert_eq!(pin_on(b.path()), Some(f2));
    let cid = |text: &str| atom_cid(&text.to_string()).unwrap();
    let approve = append(
        b.path(),
        note(
            "run:verdict",
            &c,
            &judging(&f2, &["verdict:approved".into()]),
            "2026-12-13T10:04:00Z",
        ),
    );
    let accept = append(
        b.path(),
        note(
            "run:verdict",
            &c,
            &attributed(&[
                "purpose:acceptance".into(),
                "verdict:approved".into(),
                format!("appointment:{}", cid("appointment")),
                format!("fulfillment:{f2}"),
                format!("review:{approve}"),
                "report-path:reports/a.json".into(),
                format!("report-cid:{}", cid("report")),
                format!("scope-cid:{}", scope()),
            ]),
            "2026-12-13T10:05:00Z",
        ),
    );
    repair(b.path(), Mode::Write, &[]);
    let pin = pin_on(cc.path()).unwrap();
    let c_red = append(
        cc.path(),
        note(
            "run:verdict",
            &c,
            &judging(&pin, &["verdict:changes-requested".into()]),
            "2026-12-13T10:06:00Z",
        ),
    );
    repair(cc.path(), Mode::Write, &[]);
    assert_eq!(crossed_evidence(cc.path(), &c_red), Some(f2));
    let siblings = || {
        [
            (
                &b_key,
                b_store.as_str(),
                own_folded(b.path(), &b_key.did_key()),
            ),
            (
                &c_key,
                c_store.as_str(),
                own_folded(cc.path(), &c_key.did_key()),
            ),
        ]
    };
    let read = home_evidence(a.path(), &c, &siblings());
    assert!(
        read.acceptance_records.contains(&accept.to_string()),
        "{read:?}"
    );
    assert!(subsequent(&read, &c_red), "{:?}", read.issues);
    assert_ne!(read.acceptance, "accepted", "{read:?}");
    // A third fulfilment folds on C; a later repair moves nothing and keeps the recorded pin.
    append(a.path(), fulfil(&c, "2026-12-13T10:07:00Z"));
    repair(a.path(), Mode::Write, &[]);
    fold_into(cc.path(), &own_folded(a.path(), &a_did));
    let again = repair(cc.path(), Mode::Write, &[]);
    assert_eq!((again.appended, again.divergent), (0, 0), "{again:?}");
    assert_eq!(crossed_evidence(cc.path(), &c_red), Some(f2));
}

/// Evidence resources over a real checkout whose household is the one given: `None` is a view
/// that reads no household at all.
struct Viewing<'a> {
    root: &'a Path,
    household: Option<std::rc::Rc<household::Household>>,
}

impl super::super::acceptance::EvidenceResources for Viewing<'_> {
    fn read_text(&self, path: &str) -> crate::flow::FlowResult<String> {
        self.root.read_text(path)
    }
    fn actor_identity(&self, id: &Cid) -> crate::flow::FlowResult<String> {
        self.root.actor_identity(id)
    }
    fn actor_session(&self, id: &Cid) -> crate::flow::FlowResult<String> {
        self.root.actor_session(id)
    }
    fn household(&self) -> Option<std::rc::Rc<household::Household>> {
        self.household.clone()
    }
}

#[test]
fn a_household_read_error_withholds_accepted_and_an_empty_or_local_view_does_not() {
    // Review of 627ffe224a07: a local acceptance stays evidence, but a household that could not
    // be read may hide a sibling's red or second decision, so `accepted` is not reported then. A
    // household read as empty, and a view that reads no household, are unchanged.
    use super::super::acceptance::{AcceptanceOptions, EvidenceResources};
    use super::super::note::{note as record_note, note_with_options, NoteActor};
    let dir = checkout();
    let root = dir.path();
    std::fs::write(root.join("scope.md"), "The intended feature").unwrap();
    let implementer =
        crate::actor::claim(root, "agent:implementer@gpt-6", "implementation").unwrap();
    let acceptor = crate::actor::claim(root, "agent:acceptor@gpt-6", "acceptance").unwrap();
    let scope = crate::flow::body_cid("The intended feature");
    let promise_record = Commitment {
        action: ReaVerb::Produce,
        provider: AgentRef("agent:implementer@gpt-6".into()),
        receiver: crate::flow::repo_agent(),
        resource_spec: ResourceSpec {
            classified_as: vec![format!("actor-claim:{}", implementer.record_cid)],
            quantity: None,
        },
        in_scope_of: scope,
        valid_from: None,
        valid_until: None,
        state: CommitmentState::Active,
        satisfies: vec![],
        bound: None,
    };
    let promise = append(root, FlowRecord::Commitment(promise_record.clone()));
    let fulfillment = append(
        root,
        FlowRecord::Event(FlowEvent {
            action: ReaVerb::Produce,
            provider: crate::flow::repo_agent(),
            receiver: crate::flow::repo_agent(),
            resource: crate::flow::body_cid("Exercised the actual CLI"),
            quantity: Magnitude::Count {
                value: 1.,
                unit: "artifact".into(),
            },
            process: None,
            in_scope_of: scope,
            fulfills: vec![promise],
            satisfies: vec![],
            classified_as: vec![],
            occurred_at: "2026-09-09T00:00:00Z".into(),
        }),
    );
    let on = promise.to_string();
    let review = record_note(
        root,
        &on,
        "verdict",
        "Technical review passed",
        None,
        Some("approved"),
        &NoteActor::default(),
    )
    .unwrap();
    let appointment = note_with_options(
        root,
        &on,
        "ruling",
        "Appoint independent acceptance",
        None,
        None,
        &NoteActor::default(),
        &AcceptanceOptions {
            appoint: Some(acceptor.record_cid),
            ..Default::default()
        },
    )
    .unwrap();
    std::fs::write(root.join("evidence.txt"), "Exercised the actual CLI").unwrap();
    let report = serde_json::json!({"intent":"Understand delivered behavior", "revision":"fixture",
        "environment":"isolated repository", "actions":["Run context"],
        "observations":["Uncertainty remains visible"],
        "evidence":[{"path":"evidence.txt","cid":crate::flow::body_cid("Exercised the actual CLI").to_string()}],
        "limitations":[]});
    std::fs::write(root.join("acceptance.json"), report.to_string()).unwrap();
    let accepted = note_with_options(
        root,
        &on,
        "verdict",
        "Used the feature against its intent",
        None,
        Some("approved"),
        &NoteActor {
            session: Some("acceptance".into()),
            as_ref: None,
        },
        &AcceptanceOptions {
            purpose: Some("acceptance".into()),
            appointment: Some(appointment.record_cid),
            fulfillment: Some(fulfillment.to_string()),
            review: Some(review.record_cid),
            report: Some("acceptance.json".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let local = local_records(records(root));
    let read = |household: Option<household::Household>| {
        let view = Viewing {
            root,
            household: household.map(std::rc::Rc::new),
        };
        assert!(view.read_text("scope.md").is_ok());
        super::super::reconciliation::commitment_evidence(
            &view,
            &promise,
            &promise_record,
            &local,
            Vec::new(),
        )
    };
    // A view that reads no household, and one that read an empty household: accepted.
    for household in [None, Some(household::Household::default())] {
        let evidence = read(household);
        assert_eq!(evidence.acceptance, "accepted", "{evidence:?}");
        assert!(evidence.issues.is_empty(), "{evidence:?}");
    }
    // A household read error: the acceptance stays evidence, the status is withheld with why.
    let evidence = read(Some(household::Household::unreadable_because(
        "flow store: truncated line 7".into(),
    )));
    assert_eq!(
        evidence.acceptance, "acceptance-unestablished",
        "{evidence:?}"
    );
    assert!(evidence.acceptance_records.contains(&accepted.record_cid));
    assert!(
        evidence
            .issues
            .iter()
            .any(|i| i.starts_with("not established: unknown: accepted here")
                && i.contains("flow store: truncated line 7")),
        "{evidence:?}"
    );
    assert!(
        evidence
            .crossed
            .iter()
            .any(|l| l.contains("flow store: truncated line 7")),
        "{evidence:?}"
    );
}

#[test]
fn a_sibling_acceptance_whose_linked_review_has_not_crossed_reads_unknown() {
    // T2: a complete acceptance prefix from B names a review (a third device's, say) that has not
    // crossed here. The home device reads that as unknown and not established, never accepted
    // and never a damaged record to revalidate.
    let fx = home_and_sibling();
    let a = fx.a.path();
    let read = home_evidence(
        a,
        &fx.commitment,
        &[(&fx.key, fx.b_store.as_str(), fx.b_envelopes.clone())],
    );
    assert_eq!(read.acceptance, "acceptance-unestablished", "{read:?}");
    assert!(
        read.issues
            .iter()
            .any(|i| i.contains("not established: unknown: its appointment")),
        "{:?}",
        read.issues
    );
    // A local acceptance with a missing link is damage, and still reads as revalidation.
    let local = append(a, attributed_acceptance(&fx.commitment));
    let read = home_evidence(a, &fx.commitment, &[]);
    assert!(read.acceptance_records.contains(&local.to_string()));
    assert_eq!(read.acceptance, "revalidation-required", "{read:?}");
}

#[test]
fn a_household_that_cannot_be_read_says_unknown_not_nothing() {
    // T2: `Household::at` on a ledger it cannot read keeps the reason, and the reading says
    // unknown rather than reading as nothing crossed.
    let dir = checkout();
    let log = dir.path().join(".eprfs/status/flows.jsonl");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(&log, "{ not a record\n").unwrap();
    let household = household::read(dir.path());
    assert!(household.unreadable().is_some());
    let fine = incarnated();
    assert!(household::read(fine.path()).unreadable().is_none());
}

#[test]
fn a_v1_envelope_derivation_is_pinned_byte_for_byte() {
    // `station-record@1` bytes and CIDs do not move with the rework: the derivation of a fixed
    // record is pinned here.
    let fixed = |text: &str| atom_cid(&text.to_string()).unwrap();
    let record = StationRecord {
        kind: "verdict",
        record: fixed("record"),
        commitment: fixed("commitment"),
        intent: intent_for("h", "a").unwrap().0,
        address: "h/a".into(),
        evidence: Some(fixed("fulfilment")),
        verdict: Some("approved".into()),
        supersedes: None,
        wording: None,
        prose: Some("looks right".into()),
        provider: AgentRef("agent:reviewer@test".into()),
        receiver: AgentRef(REPO.into()),
        in_scope_of: scope(),
        occurred_at: "2026-12-13T10:02:00Z".into(),
        attribution: Vec::new(),
    };
    let event = crossing_event(&record, &fixed("store"), Some(&fixed("prev")));
    validate(&event).unwrap();
    assert_eq!(slot(&event.classified_as, "measure:"), Some(MEASURE));
    assert_eq!(
        FlowRecord::Event(event).cid().unwrap().to_string(),
        "bafyreihxw253xtdxqdlgtscz4e5iw6k2q4qb3huy7hmjdoibigscbzozmi"
    );
}
