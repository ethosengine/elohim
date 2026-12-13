//! A child that declares no bound runs under the bounding driver exactly as under the native one.
//!
//! Every device's supervisor runs the bounding driver, and every child a device declares today
//! (its `steward-peer` among them) declares no quota and no required tier. So the property the
//! fleet rests on is this: for such a child, the bounding driver changes nothing but what it
//! records about bounding. One manifest runs twice, once under [`NativeDriver`] and once under
//! [`BoundingDriver::sense`] holding the berth's lock, and everything observable is compared:
//!
//! - what the child sees of itself: argv, environment, working directory, stdin, process group and
//!   session against its parent's, nice, rlimits, blocked and ignored signals;
//! - what it says: the stdout and stderr lines the witness keeps;
//! - how it ends: an exit status of its own, and a stop by the supervisor's shutdown signal
//!   (which reaches the child through the driver's `signal`);
//! - what is recorded: per witness, the exit class, the verdict, the kept lines, no breach; per
//!   passport entry, the tier, no enforcement record, readiness.
//!
//! The one thing allowed to differ is the child's cgroup, and only where ark's own cgroup is
//! delegated to it alone (`systemd-run --user --scope -p Delegate=yes -- <this test binary>`):
//! there ark moves itself into its supervisor leaf and an unbounded child is started beside it,
//! inside that leaf, with no knob written. Anywhere else (a shared terminal scope, a container
//! root) the enclosure touches nothing and the cgroup is equal too. Which case ran is printed.
#![cfg(target_os = "linux")]

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

use ark_core::{
    berth::Berth,
    manifest::{
        ArtifactRef, ChildPolicy, ChildSpec, Probe, ProcessKind, Restart, RuntimeManifest, Shutdown,
    },
    Passport, RuntimeScope, WitnessSink,
};
use ark_supervisor::{
    driver::Driver,
    enforce::{cgroup_of, BerthLock, BoundingDriver},
    native::{sha256_file, NativeDriver},
    spool::Spool,
    supervisor::{Supervisor, SystemClock},
};
use serde_json::Value;

const SHELL: &str = "/bin/sh";

/// What the child writes about itself, into `$1/<name>.facts`. Nothing that names a pid or a
/// time: the two runs must be comparable byte for byte. No braces: argv is a berth template.
const FACTS: &str = r#"
out="$1/$2.facts"
(
  echo "argv: $0 $*"
  echo "cwd: $(pwd)"
  echo "stdin: $(readlink /proc/self/fd/0)"
  set -- $(cut -d' ' -f5,6 /proc/$$/stat) $(cut -d' ' -f5,6 /proc/$PPID/stat)
  [ "$1" = "$3" ] && echo "pgrp: parent's" || echo "pgrp: own"
  [ "$2" = "$4" ] && echo "session: parent's" || echo "session: own"
  echo "nice: $(cut -d' ' -f19 /proc/self/stat)"
  grep -E '^(SigBlk|SigIgn|NoNewPrivs)' /proc/self/status
  cat /proc/self/limits
  env | grep -Ev '^(_|PWD|SHLVL|OLDPWD)=' | LC_ALL=C sort
) > "$out"
cat /proc/self/cgroup > "$out.cgroup"
"#;

fn child(name: &str, body: &str, facts: &Path, readiness: Vec<Probe>) -> ChildSpec {
    ChildSpec {
        name: name.to_string(),
        kind: ProcessKind::Native,
        artifact: ArtifactRef::Pinned {
            cid: None,
            sha256: sha256_file(Path::new(SHELL)).unwrap(),
            bytes: None,
        },
        argv: vec![
            "{artifact}".into(),
            "-c".into(),
            format!("{FACTS}\n{body}"),
            "parity".into(),
            facts.display().to_string(),
            name.to_string(),
        ],
        readiness,
        policy: ChildPolicy {
            restart: Restart::Temporary,
            shutdown: Shutdown {
                signal: 15,
                grace_ms: 3000,
                ..Shutdown::default()
            },
            ..ChildPolicy::default()
        },
        quota: None,
        ..ChildSpec::default()
    }
}

fn manifest(facts: &Path) -> RuntimeManifest {
    RuntimeManifest {
        processes: vec![
            child(
                "exits",
                "echo said-out; echo said-err >&2; exit 7",
                facts,
                Vec::new(),
            ),
            child(
                "stays",
                "trap 'echo got-term > \"$1/stays.term\"; exit 0' TERM; echo booted; while :; do sleep 0.05; done",
                facts,
                vec![Probe::StdoutLine {
                    contains: "booted".into(),
                    patience_ms: 5000,
                }],
            ),
        ],
        ..RuntimeManifest::default()
    }
}

fn berth_for(manifest: &RuntimeManifest, data_root: PathBuf) -> Berth {
    Berth {
        manifest: manifest.cid().unwrap(),
        data_root,
        artifacts: manifest
            .processes
            .iter()
            .map(|p| (p.name.clone(), PathBuf::from(SHELL)))
            .collect::<BTreeMap<_, _>>(),
        ..Berth::default()
    }
}

fn wait_until(what: &str, mut probe: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !probe() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// Everything recorded for one run, with the run's own paths and times taken out.
struct Observed {
    facts: BTreeMap<String, String>,
    cgroups: BTreeMap<String, String>,
    witnesses: BTreeMap<String, Value>,
    passport: BTreeMap<String, Value>,
}

/// Run the manifest under `driver` in `data_root`: let `exits` die, wait for `stays` to be ready,
/// then shut down (which stops `stays` through the driver) and read what was recorded.
fn observe(driver: Box<dyn Driver>, data_root: &Path, facts: &Path) -> Observed {
    let manifest = manifest(facts);
    let berth = berth_for(&manifest, data_root.to_path_buf());
    let scope = Supervisor::scope_for(&manifest, &berth).unwrap();
    let spool = Spool::open(&berth.data_root, scope).unwrap();
    let supervisor = Supervisor::new(
        manifest.clone(),
        berth.clone(),
        driver,
        Box::new(spool),
        Box::new(SystemClock),
    )
    .unwrap();
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let reader = Spool::open(data_root, RuntimeScope::from_berth(&berth).unwrap()).unwrap();
    wait_until("exits to be witnessed and stays to be ready", || {
        if running.is_finished() {
            return true;
        }
        let died = reader
            .list_witnesses()
            .unwrap_or_default()
            .iter()
            .any(|w| w.process == "exits" && w.verdict.is_some());
        let ready = WitnessSink::load_passport(&reader)
            .ok()
            .flatten()
            .is_some_and(|p: Passport| p.processes.iter().any(|e| e.name == "stays" && e.ready));
        let cgroup = facts.join("stays.facts.cgroup").exists();
        died && ready && cgroup
    });
    assert!(
        !running.is_finished(),
        "supervision ended early: {:?}",
        running.join().unwrap()
    );
    shutdown.store(true, Ordering::SeqCst);
    wait_until("supervision to end", || running.is_finished());
    running.join().unwrap().unwrap();

    let root = data_root.display().to_string();
    let scrub = |text: String| text.replace(&root, "<root>");
    let mut observed = Observed {
        facts: BTreeMap::new(),
        cgroups: BTreeMap::new(),
        witnesses: BTreeMap::new(),
        passport: BTreeMap::new(),
    };
    observed.facts.insert(
        "stays.term".into(),
        fs::read_to_string(facts.join("stays.term")).unwrap_or_default(),
    );
    for name in ["exits", "stays"] {
        observed.facts.insert(
            name.into(),
            scrub(fs::read_to_string(facts.join(format!("{name}.facts"))).unwrap()),
        );
        observed.cgroups.insert(
            name.into(),
            fs::read_to_string(facts.join(format!("{name}.facts.cgroup"))).unwrap(),
        );
    }
    // A death is witnessed once as it happens and once more with its restart verdict; the
    // decided record is the one both runs must agree on.
    for summary in reader
        .list_witnesses()
        .unwrap()
        .into_iter()
        .filter(|s| s.verdict.is_some())
    {
        let witness = reader.read_witness(&summary.cid).unwrap();
        observed.witnesses.insert(
            witness.process.clone(),
            serde_json::json!({
                "exit": witness.exit,
                "verdict": witness.verdict,
                "refusal": witness.refusal,
                "last_stdout": witness.last_stdout,
                "last_stderr": witness.last_stderr,
                "breach": witness.breach,
                "pain": witness.pain,
                "bounded_by": witness.bounded_by,
                "artifact_sha256": witness.artifact_sha256,
                "artifact_path": witness.artifact_path,
            }),
        );
    }
    let passport = WitnessSink::load_passport(&reader).unwrap().unwrap();
    for entry in passport.processes {
        observed.passport.insert(
            entry.name.clone(),
            serde_json::json!({
                "effective_tier": entry.effective_tier,
                "enforcement": entry.enforcement,
                "ready": entry.ready,
                "artifact_sha256": entry.artifact_sha256,
                "artifact_path": entry.artifact_path,
            }),
        );
    }
    observed
}

#[test]
fn an_unbounded_child_runs_under_the_bounding_driver_as_under_the_native_one() {
    let facts = tempfile::tempdir().unwrap();
    let native_root = tempfile::tempdir().unwrap();
    let bounding_root = tempfile::tempdir().unwrap();

    let native = observe(Box::new(NativeDriver), native_root.path(), facts.path());
    for entry in fs::read_dir(facts.path()).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let own_before = cgroup_of(std::process::id());
    let berth = berth_for(&manifest(facts.path()), bounding_root.path().to_path_buf());
    let lock = BerthLock::take(&berth).unwrap();
    assert!(lock.is_some(), "a fresh berth's lock is free");
    let driver = BoundingDriver::sense(&berth, None, lock);
    let delegated = driver.not_delegated().is_none();
    eprintln!(
        "parity: the bounding driver's enclosure is {}",
        match driver.not_delegated() {
            None => "established (ark's own cgroup is delegated to it)".to_string(),
            Some(why) => format!("refused ({why:?}); nothing was moved"),
        }
    );
    let bounding = observe(Box::new(driver), bounding_root.path(), facts.path());
    // Dropping the driver dissolves the enclosure and gives this process (standing in for ark)
    // back the cgroup it was started in.
    assert_eq!(cgroup_of(std::process::id()), own_before);

    // The child's own view, its lines, its deaths and the records: equal.
    assert_eq!(native.facts, bounding.facts);
    assert_eq!(native.witnesses, bounding.witnesses);
    assert_eq!(native.passport, bounding.passport);
    // `stays` is stopped by the shutdown, which writes no death witness; `exits` died on its own.
    assert_eq!(native.witnesses.len(), 1, "{:?}", native.witnesses.keys());
    assert!(native.witnesses["exits"]["verdict"].is_object());
    assert_eq!(native.witnesses["exits"]["exit"]["code"], 7);
    assert!(native.passport["stays"]["enforcement"].is_null());
    assert_eq!(native.passport["stays"]["effective_tier"], "none");
    assert!(native.facts["stays"].contains("pgrp: parent's"));
    // The shutdown's SIGTERM reached `stays` through the driver, and its trap ran.
    assert_eq!(native.facts["stays.term"], "got-term\n");

    // The cgroup: equal unless the enclosure was established, and then the child is in ark's
    // supervisor leaf, directly below the cgroup the native run's child was in.
    for name in ["exits", "stays"] {
        let (native_cg, bounding_cg) = (&native.cgroups[name], &bounding.cgroups[name]);
        eprintln!("parity: {name} cgroup native {native_cg:?} bounding {bounding_cg:?}");
        if delegated {
            let leaf = bounding_cg
                .trim_end()
                .strip_prefix(native_cg.trim_end())
                .unwrap_or_else(|| panic!("{bounding_cg} is not below {native_cg}"));
            assert!(
                leaf.starts_with("/ark-")
                    && leaf.ends_with("-supervisor")
                    && !leaf[1..].contains('/'),
                "{leaf}"
            );
        } else {
            assert_eq!(native_cg, bounding_cg);
        }
    }
}
