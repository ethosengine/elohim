//! The supervision loop against real children.
//!
//! `/bin/sh` is the artifact for every child here, hashed in the test exactly as the driver
//! hashes it before spawn, so a passing run exercises the whole path a conductor takes: a
//! declared child becomes a process, its death is learned without being consumed, a witness
//! reaches the spool before anything is decided, and the decision is recorded against the
//! same incident.
//!
//! Timing is deliberate rather than incidental. The flapper's backoff is two seconds so that
//! its third death — and therefore the run's last verdict — is reliably LATER than the
//! sigkilled child's single restart verdict, which the test waits for explicitly before it
//! waits for the give-up. Every test here stays well inside the plan's fifteen seconds.
//!
//! Two of these tests are about what the loop must NOT do: it must not let a shutdown request
//! swallow a death that already happened, and it must not leave siblings running when the
//! thread supervising one child stops existing.

use std::{
    collections::BTreeMap,
    net::TcpListener,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

use ark_core::{
    berth::Berth,
    manifest::{
        ArtifactRef, Backoff, ChildPolicy, ChildSpec, Intensity, Probe, ProcessKind,
        RuntimeManifest, Shutdown,
    },
    ExitClass, GiveUpReason, Incident, IncidentClose, Intent, IntentAction, Passport,
    ProcessSample, RestartVerdict, RuntimeScope, WitnessSink, UNIT_PROCESS_MS,
};
use ark_supervisor::{
    driver::{Driver, DriverError, Fingerprint, Recheck, Started},
    native::{sha256_file, NativeDriver},
    reaper::{reap_with_rusage, wait_nowait, ReapError},
    spool::{Spool, WitnessSummary},
    supervisor::{RunOutcome, Supervisor, SupervisorError, SystemClock},
};
use elohim_epr_rea::{fold::resource_state, store::FlowStore, store::SidecarFlowStore, ReaVerb};

const SHELL: &str = "/bin/sh";

fn shell_artifact() -> ArtifactRef {
    ArtifactRef::Pinned {
        cid: None,
        sha256: sha256_file(&PathBuf::from(SHELL)).unwrap(),
        bytes: None,
    }
}

fn policy(backoff_s: u64, grace_ms: u64) -> ChildPolicy {
    ChildPolicy {
        intensity: Intensity {
            max_deaths: 10,
            window_s: 300,
        },
        backoff: Backoff {
            min_s: backoff_s,
            max_s: backoff_s,
            steps: 0,
        },
        same_cause_limit: 3,
        shutdown: Shutdown {
            signal: 2,
            grace_ms,
        },
        ..ChildPolicy::default()
    }
}

fn child(name: &str, script: &str, readiness: Vec<Probe>, policy: ChildPolicy) -> ChildSpec {
    ChildSpec {
        name: name.to_string(),
        kind: ProcessKind::Native,
        artifact: shell_artifact(),
        argv: vec!["{artifact}".into(), "-c".into(), script.to_string()],
        readiness,
        policy,
        ..ChildSpec::default()
    }
}

fn berth_for(manifest: &RuntimeManifest, data_root: PathBuf, processes: &[&str]) -> Berth {
    Berth {
        manifest: manifest.cid().unwrap(),
        data_root,
        artifacts: processes
            .iter()
            .map(|name| (name.to_string(), PathBuf::from(SHELL)))
            .collect::<BTreeMap<_, _>>(),
        ..Berth::default()
    }
}

fn supervisor_for(manifest: &RuntimeManifest, berth: &Berth) -> Supervisor {
    supervisor_with_driver(manifest, berth, Box::new(NativeDriver))
}

fn supervisor_with_driver(
    manifest: &RuntimeManifest,
    berth: &Berth,
    driver: Box<dyn Driver>,
) -> Supervisor {
    let scope = Supervisor::scope_for(manifest, berth).unwrap();
    let spool = Spool::open(&berth.data_root, scope).unwrap();
    Supervisor::new(
        manifest.clone(),
        berth.clone(),
        driver,
        Box::new(spool),
        Box::new(SystemClock),
    )
    .unwrap()
}

/// Starts every declared child except one, which it panics on part-way through the run.
///
/// The sleep is what makes the failure a panic MID-RUN rather than a race at startup: the
/// sibling is spawned, ready, and being polled by the time this thread stops existing.
struct PanickingDriver {
    inner: NativeDriver,
    panic_on: String,
}

impl Driver for PanickingDriver {
    fn fingerprint(&self) -> Fingerprint {
        self.inner.fingerprint()
    }

    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
        if spec.name == self.panic_on {
            thread::sleep(Duration::from_millis(500));
            panic!("driver panicked starting {}", spec.name);
        }
        self.inner.start(spec, berth)
    }

    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        self.inner.signal(pid, signal)
    }

    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        self.inner.stats(pid)
    }
}

/// A second handle on the same spool, for reading what the running supervisor writes.
fn reader(berth: &Berth, manifest: &RuntimeManifest) -> Spool {
    Spool::open(
        &berth.data_root,
        RuntimeScope::from_berth(berth).unwrap_or_else(|_| panic!("berth {manifest:?} has no CID")),
    )
    .unwrap()
}

/// Polls `probe` every 50 ms until it yields a value, or panics naming what never happened.
fn wait_until<T>(what: &str, timeout: Duration, mut probe: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(value) = probe() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn passport_of(spool: &Spool) -> Option<Passport> {
    WitnessSink::load_passport(spool).unwrap()
}

fn ready_pid(spool: &Spool, process: &str) -> Option<u32> {
    passport_of(spool)?
        .processes
        .into_iter()
        .find(|entry| entry.name == process && entry.ready)
        .and_then(|entry| entry.pid)
}

fn witnesses_of(spool: &Spool, process: &str) -> Vec<WitnessSummary> {
    let mut all: Vec<WitnessSummary> = spool
        .list_witnesses()
        .unwrap()
        .into_iter()
        .filter(|summary| summary.process == process)
        .collect();
    // `list_witnesses` is newest-first; observation order reads better in assertions.
    all.reverse();
    all
}

fn decided(spool: &Spool, process: &str) -> Vec<WitnessSummary> {
    witnesses_of(spool, process)
        .into_iter()
        .filter(|summary| summary.verdict.is_some())
        .collect()
}

fn intents_of(root: &std::path::Path, process: &str) -> Vec<Intent> {
    let contents = std::fs::read_to_string(root.join("ark/intents.log")).unwrap_or_default();
    contents
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<Intent>(line).unwrap())
        .filter(|intent| intent.process == process)
        .collect()
}

fn incidents_of(spool: &Spool, process: &str) -> Vec<Incident> {
    spool
        .list_incidents()
        .unwrap()
        .into_iter()
        .filter(|incident| incident.process == process)
        .collect()
}

fn sigkill(pid: u32) {
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(pid as i32),
        nix::sys::signal::Signal::SIGKILL,
    )
    .unwrap();
}

/// Whether `pid` has died: a zombie its supervisor has not read yet, or already gone.
fn dead(pid: u32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return true;
    };
    stat.rsplit_once(") ")
        .is_some_and(|(_, rest)| rest.starts_with(['Z', 'X']))
}

#[test]
fn host_inventory_is_cached_refreshable_and_absent_from_every_written_record() {
    use host_contract::{AxisId, AxisValue, Provides};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct ObservingDriver(Arc<AtomicUsize>);
    impl Driver for ObservingDriver {
        fn provides(&self) -> Provides {
            let generation = self.0.fetch_add(1, Ordering::SeqCst);
            let mut host = Provides::default();
            host.observe(
                AxisId("isa.x86".into()),
                AxisValue::Names(std::collections::BTreeSet::from([
                    "HOST-ONLY-FEATURE".into()
                ])),
            );
            host.observe(
                AxisId("private-observer-axis".into()),
                AxisValue::Scalar(format!("PRIVATE-HOST-INVENTORY-{generation}")),
            );
            host
        }
        fn fingerprint(&self) -> Fingerprint {
            NativeDriver.fingerprint()
        }
        fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
            NativeDriver.start(spec, berth)
        }
        fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
            NativeDriver.signal(pid, signal)
        }
        fn stats(&self, pid: u32) -> Option<ProcessSample> {
            NativeDriver.stats(pid)
        }
    }

    let root = tempfile::tempdir().unwrap();
    let manifest = RuntimeManifest {
        processes: vec![child("child", "exit 0", Vec::new(), policy(0, 100))],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().into(), &["child"]);
    let calls = Arc::new(AtomicUsize::new(0));
    let mut supervisor =
        supervisor_with_driver(&manifest, &berth, Box::new(ObservingDriver(calls.clone())));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let debug = format!("{supervisor:?}");
    for axis in ["isa.x86", "private-observer-axis"] {
        assert!(debug.contains(axis));
    }
    for private in ["HOST-ONLY-FEATURE", "PRIVATE-HOST-INVENTORY"] {
        assert!(!debug.contains(private));
    }
    let first = supervisor.provides().clone();
    assert_eq!(supervisor.provides(), &first);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    supervisor.reobserve_host();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_ne!(supervisor.provides(), &first);
    supervisor.run().unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    // Include declarations as well as every record emitted by an actual run:
    // passport, intent journal, witness JSON/CBOR, tally and REA flow records.
    std::fs::write(
        root.path().join("berth.json"),
        serde_json::to_vec(&berth).unwrap(),
    )
    .unwrap();
    fn inspect(path: &std::path::Path, count: &mut usize) {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                inspect(&path, count);
            } else {
                let bytes = std::fs::read(path).unwrap();
                let text = String::from_utf8_lossy(&bytes);
                for private in [
                    "PRIVATE-HOST-INVENTORY",
                    "private-observer-axis",
                    "\"provides\"",
                ] {
                    assert!(!text.contains(private), "host inventory reached a record");
                }
                *count += 1;
            }
        }
    }
    let mut count = 0;
    inspect(root.path(), &mut count);
    assert!(
        count >= 5,
        "exercise real record writers, not an empty directory"
    );
}

#[test]
fn a_sigkilled_child_leaves_a_witness_then_restarts_then_gives_up_on_same_cause() {
    let data_root = tempfile::tempdir().unwrap();
    let manifest = RuntimeManifest {
        processes: vec![
            child(
                "child",
                "echo booted; exec sleep 300",
                vec![Probe::StdoutLine {
                    contains: "booted".to_string(),
                    patience_ms: 5_000,
                }],
                policy(0, 1_000),
            ),
            // No readiness ladder: a child that declares no probe never claims to be ready,
            // so its death window is never reset and three identical fast deaths accumulate.
            child("flapper", "exit 7", Vec::new(), policy(2, 1_000)),
        ],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data_root.path().into(), &["child", "flapper"]);
    let spool = reader(&berth, &manifest);

    let supervisor = supervisor_for(&manifest, &berth);
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());

    // The child boots, is witnessed dying by signal 9, and comes back.
    let first_pid = wait_until("the child to become ready", Duration::from_secs(10), || {
        ready_pid(&spool, "child")
    });
    sigkill(first_pid);

    let restart = wait_until(
        "the child's restart verdict",
        Duration::from_secs(10),
        || decided(&spool, "child").into_iter().next(),
    );
    assert_eq!(
        restart.exit,
        ExitClass::Signaled {
            signal: 9,
            core_dumped: false
        }
    );
    assert_eq!(
        restart.verdict,
        Some(RestartVerdict::Restart {
            after_s: 0,
            attempt: 0
        })
    );
    assert_eq!(restart.pid, first_pid);

    // Two writes, one death: the write-ahead copy carries no verdict, and both address the
    // same incident — the first CID is the record that survives a crash mid-decision.
    let both = witnesses_of(&spool, "child");
    assert_eq!(
        both.len(),
        2,
        "one death leaves a write-ahead witness and a decided one"
    );
    let write_ahead = both
        .iter()
        .find(|summary| summary.verdict.is_none())
        .expect("the write-ahead witness is durable before anything is decided");
    let witnessed_passport = spool.read_witness(&write_ahead.cid).unwrap().passport;
    let witnessed_child = witnessed_passport
        .processes
        .iter()
        .find(|entry| entry.name == "child")
        .expect("the witness passport carries the child process");
    assert_eq!(witnessed_child.pid, Some(first_pid));
    assert!(
        witnessed_child.ready,
        "the witness carries the passport as it stood at the moment of death"
    );
    assert_eq!(write_ahead.incident, restart.incident);
    assert_ne!(write_ahead.cid, restart.cid);

    let second_pid = wait_until(
        "the child to become ready again",
        Duration::from_secs(10),
        || ready_pid(&spool, "child").filter(|pid| *pid != first_pid),
    );

    let child_incident = wait_until(
        "the child's incident to close",
        Duration::from_secs(10),
        || {
            incidents_of(&spool, "child")
                .into_iter()
                .find(|incident| incident.closed.is_some())
        },
    );
    assert!(matches!(
        child_incident.closed,
        Some(IncidentClose::ReadyAgain { .. })
    ));
    assert_eq!(child_incident.id, restart.incident);
    assert_eq!(
        child_incident.witnesses,
        vec![write_ahead.cid.clone(), restart.cid.clone()],
        "the incident holds both addresses of the one death, in write order"
    );
    assert_eq!(
        child_incident.restarts.len(),
        1,
        "the restart intent is an incident output"
    );

    // Write-ahead intents, in order, before the actions they name.
    let child_intents = intents_of(data_root.path(), "child");
    assert_eq!(
        child_intents
            .iter()
            .map(|intent| intent.action.clone())
            .collect::<Vec<_>>(),
        vec![
            IntentAction::Spawn,
            IntentAction::Restart {
                attempt: 0,
                after_s: 0
            },
        ]
    );

    // The flapper dies on its own, three times, with one cause — and is given up on.
    let give_up = wait_until("the flapper to give up", Duration::from_secs(12), || {
        decided(&spool, "flapper")
            .into_iter()
            .find(|summary| matches!(summary.verdict, Some(RestartVerdict::GiveUp { .. })))
    });
    let Some(RestartVerdict::GiveUp {
        reason: GiveUpReason::SameCause { key, count },
    }) = give_up.verdict.clone()
    else {
        panic!("expected a same-cause give-up, got {:?}", give_up.verdict);
    };
    assert_eq!(count, 3);
    assert!(key.contains("exited:7"), "give-up key was {key}");

    let flapper_decided = decided(&spool, "flapper");
    assert_eq!(flapper_decided.len(), 3, "three deaths, three decisions");
    assert_eq!(
        witnesses_of(&spool, "flapper").len(),
        6,
        "each death is written twice"
    );
    assert_eq!(
        flapper_decided[0].exit,
        ExitClass::Exited { code: 7 },
        "the flapper exits 7 every time"
    );

    shutdown.store(true, Ordering::SeqCst);
    let outcome: RunOutcome = running
        .join()
        .expect("the supervisor thread panicked")
        .expect("the supervisor returned an error");

    assert_eq!(
        outcome.exit_code, 3,
        "a process was permanently abandoned, so the run did not deliver the manifest"
    );
    assert!(matches!(
        outcome.passport.last_verdict,
        Some(RestartVerdict::GiveUp { .. })
    ));
    assert!(
        outcome.passport.processes.iter().all(|entry| !entry.ready),
        "no process is still running once the run has ended"
    );

    // Nothing is left for anyone else to reap: every pid this run created is consumed.
    for pid in [first_pid, second_pid]
        .into_iter()
        .chain(flapper_decided.iter().map(|summary| summary.pid))
    {
        assert!(
            wait_nowait(pid).is_err(),
            "pid {pid} was left unreaped by the supervision loop"
        );
    }

    // A6 — the runtime's records ARE valueflow records: three deaths, three `Consume` events
    // denominated in process-ms, folded by the same mechanism `epr flow` reads.
    let flows = SidecarFlowStore::open(&data_root.path().join("ark")).unwrap();
    let events: Vec<_> = flows
        .events()
        .unwrap()
        .into_iter()
        .map(|(_, event)| event)
        .collect();
    let flapper_deaths: Vec<_> = events
        .iter()
        .filter(|event| {
            event.classified_as.iter().any(|tag| tag == "runtime:death")
                && event.classified_as.iter().any(|tag| tag == "flapper")
        })
        .cloned()
        .collect();
    assert_eq!(
        flapper_deaths.len(),
        3,
        "one death event per death, never per write"
    );

    let mut consumed = 0u64;
    for event in &flapper_deaths {
        assert_eq!(event.action, ReaVerb::Consume);
        let state = resource_state(&event.resource, &events);
        assert_eq!(state.event_count, 1, "each witness is its own resource");
        assert!(
            state.total(ReaVerb::Consume, UNIT_PROCESS_MS) > 0.0,
            "a death event carries the process-ms it actually consumed"
        );
        consumed += state.event_count;
    }
    assert_eq!(consumed, 3);

    assert!(
        flows.open_pain().unwrap().is_empty(),
        "under manifest policy there is no promise to be in pain about — honest absence, not a zero"
    );
}

#[test]
fn shutdown_sends_policy_signal_then_kills_after_grace() {
    let data_root = tempfile::tempdir().unwrap();
    // `trap "" INT` sets SIG_IGN, which survives `exec` — so the single `sleep` process the
    // supervisor holds ignores the policy signal and must be killed after the grace period.
    let manifest = RuntimeManifest {
        processes: vec![child(
            "stubborn",
            "trap \"\" INT; echo booted; exec sleep 300",
            vec![Probe::StdoutLine {
                contains: "booted".to_string(),
                patience_ms: 5_000,
            }],
            policy(0, 300),
        )],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data_root.path().into(), &["stubborn"]);
    let spool = reader(&berth, &manifest);

    let supervisor = supervisor_for(&manifest, &berth);
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());

    let pid = wait_until("the child to become ready", Duration::from_secs(10), || {
        ready_pid(&spool, "stubborn")
    });

    let requested = Instant::now();
    shutdown.store(true, Ordering::SeqCst);
    let outcome = running
        .join()
        .expect("the supervisor thread panicked")
        .expect("the supervisor returned an error");

    let elapsed = requested.elapsed();
    assert!(
        elapsed >= Duration::from_millis(300),
        "the stubborn child must receive its full declared grace period"
    );
    // Joining includes polling, durable intent/witness fsyncs and reaping, not
    // only the 300ms grace. Leave a bounded integration-test budget for shared
    // host scheduling; this is not a one-second storage-latency contract.
    assert!(
        elapsed < Duration::from_secs(5),
        "shutdown did not finish within its test budget: {elapsed:?}"
    );
    assert_eq!(outcome.exit_code, 0, "a clean shutdown is not a failure");
    assert!(wait_nowait(pid).is_err(), "pid {pid} was left unreaped");

    let intents = intents_of(data_root.path(), "stubborn");
    let actions: Vec<_> = intents.iter().map(|intent| intent.action.clone()).collect();
    assert_eq!(
        actions,
        vec![
            IntentAction::Spawn,
            IntentAction::Stop {
                signal: 2,
                grace_ms: 300
            },
            IntentAction::Kill,
        ],
        "the policy signal is recorded with the policy's own grace, then the kill that followed"
    );

    // A stop is not a death: nothing was witnessed, and the incident closed as stopped.
    assert!(witnesses_of(&spool, "stubborn").is_empty());
}

#[test]
fn a_death_during_the_poll_sleep_is_witnessed_and_never_laundered_into_a_stop() {
    let data_root = tempfile::tempdir().unwrap();
    // One same-cause death is enough to give up, so the run ends ON the death rather than on a
    // restart the raised flag would then stop — which would close the incident as `Stopped`
    // for an honest reason and hide the dishonest one this test is about.
    let mut policy = policy(0, 300);
    policy.same_cause_limit = 1;
    let manifest = RuntimeManifest {
        processes: vec![child(
            "child",
            "echo booted; exec sleep 300",
            vec![Probe::StdoutLine {
                contains: "booted".to_string(),
                patience_ms: 5_000,
            }],
            policy,
        )],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data_root.path().into(), &["child"]);
    let spool = reader(&berth, &manifest);

    let supervisor = supervisor_for(&manifest, &berth);
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());

    let pid = wait_until("the child to become ready", Duration::from_secs(10), || {
        ready_pid(&spool, "child")
    });

    // Both happen inside one poll interval, so the loop wakes owing two answers at once: a
    // child that is already dead, and a flag that says stop. The death is the one that cannot
    // be recovered later, so the death is the one that must be read first. A SIGKILL is only
    // asked for when `kill` returns: a flag raised before the child has died stops a living one.
    sigkill(pid);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !dead(pid) {
        assert!(Instant::now() < deadline, "pid {pid} outlived its SIGKILL");
        thread::sleep(Duration::from_millis(1));
    }
    shutdown.store(true, Ordering::SeqCst);

    let outcome = running
        .join()
        .expect("the supervisor thread panicked")
        .expect("the supervisor returned an error");

    let witnesses = witnesses_of(&spool, "child");
    assert!(
        !witnesses.is_empty(),
        "the SIGKILL was laundered into a clean stop: no witness reached the spool"
    );
    assert_eq!(
        witnesses[0].exit,
        ExitClass::Signaled {
            signal: 9,
            core_dumped: false
        },
        "the witness records the signal that actually killed the child"
    );

    let incident = wait_until("the child's incident", Duration::from_secs(5), || {
        incidents_of(&spool, "child").into_iter().next()
    });
    assert!(
        !matches!(incident.closed, Some(IncidentClose::Stopped { .. })),
        "a death was closed as if the ark had meant it: {:?}",
        incident.closed
    );
    assert!(
        matches!(incident.closed, Some(IncidentClose::GaveUp { .. })),
        "the incident closes on the verdict the death earned: {:?}",
        incident.closed
    );

    let actions: Vec<_> = intents_of(data_root.path(), "child")
        .into_iter()
        .map(|intent| intent.action)
        .collect();
    assert!(
        !actions
            .iter()
            .any(|action| matches!(action, IntentAction::Stop { .. })),
        "nothing was stopped — the child was already dead: {actions:?}"
    );

    assert_eq!(
        outcome.exit_code, 3,
        "the child was permanently abandoned after its death"
    );
    assert!(wait_nowait(pid).is_err(), "pid {pid} was left unreaped");
}

#[test]
fn a_panicking_supervision_thread_stops_its_siblings_and_fails_the_run() {
    let data_root = tempfile::tempdir().unwrap();
    let manifest = RuntimeManifest {
        processes: vec![
            child(
                "sibling",
                "echo booted; exec sleep 300",
                vec![Probe::StdoutLine {
                    contains: "booted".to_string(),
                    patience_ms: 5_000,
                }],
                policy(0, 300),
            ),
            child("exploder", "exec sleep 300", Vec::new(), policy(0, 300)),
        ],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data_root.path().into(), &["sibling", "exploder"]);
    let spool = reader(&berth, &manifest);

    let supervisor = supervisor_with_driver(
        &manifest,
        &berth,
        Box::new(PanickingDriver {
            inner: NativeDriver,
            panic_on: "exploder".to_string(),
        }),
    );
    let running = thread::spawn(move || supervisor.run());

    let pid = wait_until(
        "the sibling to become ready",
        Duration::from_secs(10),
        || ready_pid(&spool, "sibling"),
    );

    // Without a guard on the unwind this join never returns: the panicked thread asked for
    // nothing, and the sibling would go on sleeping for its declared three hundred seconds.
    let error = running
        .join()
        .expect("the test's own thread")
        .expect_err("a run with an unsupervised child is not a success");
    assert!(
        matches!(&error, SupervisorError::Panicked { process } if process == "exploder"),
        "the run names the thread that stopped existing, got {error:?}"
    );

    let actions: Vec<_> = intents_of(data_root.path(), "sibling")
        .into_iter()
        .map(|intent| intent.action)
        .collect();
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, IntentAction::Stop { .. })),
        "the sibling was never asked to stop: {actions:?}"
    );
    assert!(
        witnesses_of(&spool, "sibling").is_empty(),
        "the sibling was stopped, not killed off — a stop is not a death"
    );
    assert!(
        wait_nowait(pid).is_err(),
        "the sibling {pid} outlived the run that could no longer supervise it"
    );
}

/// A real-time signal is a death like any other: it is witnessed, judged and does not end the run.
#[cfg(target_os = "linux")]
#[test]
fn a_death_by_a_realtime_signal_is_witnessed_and_judged() {
    let root = tempfile::tempdir().unwrap();
    let signal = libc::SIGRTMIN() + 1;
    let manifest = RuntimeManifest {
        processes: vec![child(
            "child",
            &format!("kill -{signal} $$; exit 9"),
            Vec::new(),
            policy(0, 1_000),
        )],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().into(), &["child"]);
    let outcome = supervisor_for(&manifest, &berth).run();
    assert!(
        matches!(&outcome, Ok(RunOutcome { exit_code: 3, .. })),
        "the governor gives up on it, ark does not fail: {outcome:?}"
    );
    let deaths = decided(&reader(&berth, &manifest), "child");
    assert_eq!(deaths.len(), 3, "same_cause_limit deaths: {deaths:?}");
    for death in deaths {
        assert_eq!(
            death.exit,
            ExitClass::Signaled {
                signal,
                core_dumped: false
            }
        );
    }
}

/// The native driver, for a run that fails around a live child. A start returns only once the
/// child has made its `up` file, so the child is past its own set-up whatever fails next.
struct WitnessedDriver {
    up: PathBuf,
    /// Panic when the running child's executable is asked for (its worker's first look at it).
    panic_on_look: bool,
    started: std::sync::Arc<std::sync::Mutex<Option<u32>>>,
}

impl Driver for WitnessedDriver {
    fn fingerprint(&self) -> Fingerprint {
        NativeDriver.fingerprint()
    }

    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
        let started = NativeDriver.start(spec, berth)?;
        *self.started.lock().unwrap() = Some(started.pid);
        wait_until("the child to be up", Duration::from_secs(10), || {
            self.up.exists().then_some(())
        });
        Ok(started)
    }

    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        NativeDriver.signal(pid, signal)
    }

    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        NativeDriver.stats(pid)
    }

    fn running_artifact_sha256(&self, pid: u32) -> Option<String> {
        assert!(!self.panic_on_look, "driver panicked looking at {pid}");
        NativeDriver.running_artifact_sha256(pid)
    }
}

/// What a run that failed around its one child left behind.
struct FailedRun {
    result: Result<RunOutcome, SupervisorError>,
    /// The child the driver started, if it started one.
    pid: Option<u32>,
    /// The child had been reaped when the run returned.
    reaped: bool,
    /// The child was still running when the run returned.
    alive: bool,
    /// The child was given its own stop signal and acted on it.
    stopped_itself: bool,
    entry: ark_core::passport::ProcessPassport,
}

/// Runs one child under [`WitnessedDriver`] until the run fails by itself. The child leaves a file
/// when its stop signal reaches it, or ignores that signal when it is `stubborn`.
fn run_that_fails(
    stubborn: bool,
    panic_on_look: bool,
    root: &std::path::Path,
    rig: impl FnOnce(&RuntimeManifest, &Berth, Box<dyn Driver>) -> Supervisor,
) -> FailedRun {
    let (up, stopped) = (root.join("up"), root.join("stopped"));
    let on_stop = if stubborn {
        String::new()
    } else {
        format!(": > {}; exit 0", stopped.display())
    };
    let script = format!(
        "trap '{on_stop}' INT; : > {}; while :; do sleep 0.05; done",
        up.display()
    );
    let look = Probe::ExecutableIdentity {
        patience_ms: 10_000,
    };
    let manifest = RuntimeManifest {
        processes: vec![child("child", &script, vec![look], policy(0, 1_000))],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.join("data"), &["child"]);
    let started = std::sync::Arc::default();
    let supervisor = rig(
        &manifest,
        &berth,
        Box::new(WitnessedDriver {
            up,
            panic_on_look,
            started: std::sync::Arc::clone(&started),
        }),
    );
    let running = thread::spawn(move || supervisor.run());
    wait_until("the run to end", Duration::from_secs(20), || {
        running.is_finished().then_some(())
    });
    let result = running.join().unwrap();
    let pid = *started.lock().unwrap();
    let left = pid.map(wait_nowait);
    let reaped = matches!(left, None | Some(Err(ReapError::NoSuchChild { .. })));
    if let Some(pid) = pid.filter(|_| !reaped) {
        // The test leaves it neither running nor a zombie, whichever way the assertions go.
        sigkill(pid);
        reap_with_rusage(pid).unwrap();
    }
    FailedRun {
        result,
        pid,
        reaped,
        alive: matches!(left, Some(Ok(ark_supervisor::WaitEvent::StillRunning))),
        stopped_itself: stopped.exists(),
        entry: passport_of(&reader(&berth, &manifest))
            .unwrap()
            .processes
            .remove(0),
    }
}

/// A spool that refuses every kill intent.
struct NoKillIntent(Spool);

impl WitnessSink for NoKillIntent {
    fn intent(&mut self, i: &Intent) -> Result<(), ark_core::SinkError> {
        if matches!(i.action, IntentAction::Kill) {
            return Err(ark_core::SinkError::Io("injected: no kill intent".into()));
        }
        self.0.intent(i)
    }
    fn witness(&mut self, w: &ark_core::DeathWitness) -> Result<String, ark_core::SinkError> {
        self.0.witness(w)
    }
    fn incident(&mut self, i: &Incident) -> Result<(), ark_core::SinkError> {
        self.0.incident(i)
    }
    fn passport(&mut self, p: &Passport) -> Result<(), ark_core::SinkError> {
        self.0.passport(p)
    }
    fn tally(
        &mut self,
        process: &str,
        t: &ark_core::DeathTally,
    ) -> Result<(), ark_core::SinkError> {
        self.0.tally(process, t)
    }
    fn load_tally(
        &self,
        process: &str,
    ) -> Result<Option<ark_core::DeathTally>, ark_core::SinkError> {
        self.0.load_tally(process)
    }
    fn load_passport(&self) -> Result<Option<Passport>, ark_core::SinkError> {
        self.0.load_passport()
    }
}

/// Asks for the run's stop once its child is ready.
fn stop_once_ready(supervisor: &Supervisor, spool: Spool) {
    let shutdown = supervisor.shutdown_flag();
    thread::spawn(move || {
        wait_until("the child to be ready", Duration::from_secs(10), || {
            ready_pid(&spool, "child")
        });
        shutdown.store(true, Ordering::SeqCst);
    });
}

#[test]
fn a_log_that_cannot_be_opened_starts_no_child() {
    let root = tempfile::tempdir().unwrap();
    let run = run_that_fails(false, false, root.path(), |manifest, berth, driver| {
        // A directory where the child's log belongs.
        std::fs::create_dir_all(berth.data_root.join("ark/logs/child.stderr.log")).unwrap();
        supervisor_with_driver(manifest, berth, driver)
    });
    assert!(
        matches!(&run.result, Err(SupervisorError::Io { path, .. }) if path.ends_with("child.stderr.log")),
        "{:?}",
        run.result
    );
    assert_eq!(
        run.pid, None,
        "a child was started that could not be logged"
    );
}

#[test]
fn a_passport_that_cannot_be_written_after_a_start_leaves_no_child() {
    let root = tempfile::tempdir().unwrap();
    // It ignores its stop signal: only the kill after its grace ends it.
    let run = run_that_fails(true, false, root.path(), |manifest, berth, driver| {
        supervisor_with_flaky_sink(manifest, berth, driver, |passport| {
            passport.processes.iter().any(|entry| entry.pid.is_some())
        })
        .0
    });
    assert!(run.reaped, "pid {:?} outlived the run", run.pid);
    assert!(run.pid.is_some());
    assert!(
        matches!(&run.result, Err(SupervisorError::Sink(error)) if error.to_string().contains("the disk refused")),
        "the first error is the one returned: {:?}",
        run.result
    );
    assert_eq!(run.entry.pid, None, "the passport names a child that ended");
}

/// The child is up and the passport names it: a later record that fails ends ark, not the child.
/// This holds for a child WITHOUT a bound, as here: a bounded one has a parent-death signal
/// (`PR_SET_PDEATHSIG`), and the kernel kills it when its worker's thread ends.
#[test]
fn a_recorded_child_outlives_a_later_passport_write_that_fails() {
    let root = tempfile::tempdir().unwrap();
    let run = run_that_fails(false, false, root.path(), |manifest, berth, driver| {
        supervisor_with_flaky_sink(manifest, berth, driver, |passport| {
            passport.processes.iter().any(|entry| entry.ready)
        })
        .0
    });
    assert!(run.alive, "pid {:?} was ended with ark", run.pid);
    assert!(!run.stopped_itself, "it was signalled");
    assert_eq!(run.entry.pid, run.pid, "the passport still names it");
    assert!(
        matches!(&run.result, Err(SupervisorError::Sink(error)) if error.to_string().contains("the disk refused")),
        "{:?}",
        run.result
    );
}

/// A stop whose own intent cannot be written is never begun, so the child stays up. As above, this
/// holds only for a child without a bound.
#[test]
fn a_recorded_child_outlives_a_stop_intent_that_cannot_be_written() {
    let root = tempfile::tempdir().unwrap();
    let run = run_that_fails(false, false, root.path(), |manifest, berth, driver| {
        let (supervisor, _, _) =
            supervisor_with_refusing_sink(manifest, berth, driver, |_| false, 0, 1);
        stop_once_ready(&supervisor, reader(berth, manifest));
        supervisor
    });
    assert!(run.alive, "pid {:?} was ended with ark", run.pid);
    assert!(!run.stopped_itself, "it was signalled");
    assert_eq!(run.entry.pid, run.pid, "the passport still names it");
    assert!(
        matches!(&run.result, Err(SupervisorError::Sink(error)) if error.to_string().contains("the intent log refused")),
        "{:?}",
        run.result
    );
}

/// The stop was asked and signalled, and the child ignored it for its whole grace: the kill that
/// is due is sent although its intent cannot be written.
#[test]
fn a_stop_past_its_grace_is_finished_when_its_kill_intent_cannot_be_written() {
    let root = tempfile::tempdir().unwrap();
    let run = run_that_fails(true, false, root.path(), |manifest, berth, driver| {
        let scope = Supervisor::scope_for(manifest, berth).unwrap();
        let supervisor = Supervisor::new(
            manifest.clone(),
            berth.clone(),
            driver,
            Box::new(NoKillIntent(Spool::open(&berth.data_root, scope).unwrap())),
            Box::new(SystemClock),
        )
        .unwrap();
        stop_once_ready(&supervisor, reader(berth, manifest));
        supervisor
    });
    assert!(run.reaped, "pid {:?} outlived the run", run.pid);
    assert!(
        matches!(&run.result, Err(SupervisorError::Sink(error)) if error.to_string().contains("no kill intent")),
        "{:?}",
        run.result
    );
    assert_eq!(run.entry.pid, None, "the passport names a child that ended");
}

/// A panic leaves a recorded child to nobody too: it is ended, by its own stop.
#[test]
fn a_worker_that_panics_ends_its_own_child() {
    let root = tempfile::tempdir().unwrap();
    let run = run_that_fails(false, true, root.path(), supervisor_with_driver);
    assert!(run.reaped, "pid {:?} outlived the run", run.pid);
    assert!(run.stopped_itself, "it was not given its own stop signal");
    assert!(
        matches!(&run.result, Err(SupervisorError::Panicked { process }) if process == "child"),
        "{:?}",
        run.result
    );
    assert_eq!(run.entry.pid, None, "the passport names a child that ended");
}

#[test]
fn a_berth_that_does_not_match_its_manifest_is_refused_before_anything_runs() {
    let data_root = tempfile::tempdir().unwrap();
    let manifest = RuntimeManifest {
        processes: vec![child("child", "exit 0", Vec::new(), policy(0, 100))],
        ..RuntimeManifest::default()
    };

    let mut wrong_cid = berth_for(&manifest, data_root.path().into(), &["child"]);
    wrong_cid.manifest = RuntimeManifest::default().cid().unwrap();
    assert!(matches!(
        Supervisor::scope_for(&manifest, &wrong_cid),
        Err(SupervisorError::BerthManifestMismatch { .. })
    ));

    let mut not_a_cid = berth_for(&manifest, data_root.path().into(), &["child"]);
    not_a_cid.manifest = "not-a-cid".to_string();
    assert!(matches!(
        Supervisor::scope_for(&manifest, &not_a_cid),
        Err(SupervisorError::BerthManifestNotACid { .. })
    ));

    let mut no_root = berth_for(&manifest, data_root.path().into(), &["child"]);
    no_root.data_root = PathBuf::new();
    assert!(matches!(
        Supervisor::scope_for(&manifest, &no_root),
        Err(SupervisorError::BerthWithoutDataRoot)
    ));

    let mut unplaced = berth_for(&manifest, data_root.path().into(), &[]);
    unplaced.artifacts.clear();
    assert!(matches!(
        Supervisor::scope_for(&manifest, &unplaced),
        Err(SupervisorError::ArtifactNotPlaced { process }) if process == "child"
    ));

    // The one shape that is accepted, so the refusals above cannot pass vacuously.
    let placed = berth_for(&manifest, data_root.path().into(), &["child"]);
    let scope = Supervisor::scope_for(&manifest, &placed).unwrap();
    assert_eq!(scope.scope.to_string(), placed.manifest);
}

/// AV: ark's start refuses a manifest whose child declares a shutdown grace above the bound,
/// naming the child, its value, the bound and the cure, before anything runs; reading the same
/// manifest is not refused.
#[test]
fn ark_refuses_to_start_a_grace_above_the_bound_and_names_the_cure() {
    let data_root = tempfile::tempdir().unwrap();
    let mut long = child("child", "exit 0", Vec::new(), policy(0, 100));
    long.policy.shutdown.grace_ms = ark_core::manifest::MAX_SHUTDOWN_GRACE_MS + 1;
    let manifest = RuntimeManifest {
        processes: vec![long],
        ..RuntimeManifest::default()
    };
    let json = serde_json::to_string(&manifest).unwrap();
    assert_eq!(RuntimeManifest::from_json(&json).unwrap(), manifest);
    let berth = berth_for(&manifest, data_root.path().into(), &["child"]);
    let refused = Supervisor::scope_for(&manifest, &berth)
        .unwrap_err()
        .to_string();
    assert!(
        refused
            .contains("process child declares shutdown grace_ms 600001, above the bound 600000 ms")
            && refused.contains("`epr device apply --base <manifest.json>`"),
        "{refused}"
    );
}

#[test]
fn delegated_child_needs_no_local_artifact_and_is_never_started() {
    let data_root = tempfile::tempdir().unwrap();
    let mut delegated = child("compute-worker", "exit 99", Vec::new(), policy(0, 100));
    delegated.kind = ProcessKind::Delegated;
    let manifest = RuntimeManifest {
        processes: vec![delegated],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data_root.path().into(), &[]);
    let outcome = supervisor_with_driver(
        &manifest,
        &berth,
        Box::new(PanickingDriver {
            inner: NativeDriver,
            panic_on: "compute-worker".into(),
        }),
    )
    .run()
    .unwrap();

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.passport.processes.len(), 1);
    assert_eq!(outcome.passport.processes[0].name, "compute-worker");
    assert_eq!(outcome.passport.processes[0].pid, None);
    assert!(!outcome.passport.processes[0].ready);
}

#[test]
fn executable_identity_rung_accepts_the_pinned_running_binary() {
    let root = tempfile::tempdir().unwrap();
    let executable = PathBuf::from(SHELL);
    let expected = sha256_file(&executable).unwrap();
    let manifest = RuntimeManifest {
        processes: vec![ChildSpec {
            name: "runtime".into(),
            artifact: ArtifactRef::Pinned {
                cid: None,
                sha256: expected.clone(),
                bytes: None,
            },
            argv: vec![
                "{artifact}".into(),
                "-c".into(),
                "while :; do sleep 0.1; done".into(),
            ],
            readiness: vec![Probe::ExecutableIdentity { patience_ms: 1000 }],
            policy: policy(0, 100),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut berth = berth_for(&manifest, root.path().into(), &["runtime"]);
    berth.artifacts.insert("runtime".into(), executable);
    let spool = reader(&berth, &manifest);
    let supervisor = supervisor_for(&manifest, &berth);
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let pid = wait_until("verified runtime identity", Duration::from_secs(5), || {
        ready_pid(&spool, "runtime")
    });
    shutdown.store(true, Ordering::SeqCst);
    let outcome = running.join().unwrap().unwrap();
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.passport.processes[0].artifact_sha256, expected);
    assert!(wait_nowait(pid).is_err());
}

#[test]
fn service_readiness_cannot_certify_a_different_executable() {
    identity_refusal(false);
}

#[test]
fn missing_driver_identity_never_falls_back_to_the_spawn_digest() {
    assert_eq!(
        PanickingDriver {
            inner: NativeDriver,
            panic_on: "unused".into()
        }
        .running_artifact_sha256(std::process::id()),
        None
    );
    identity_refusal(true);
}

fn identity_refusal(identity_unavailable: bool) {
    let root = tempfile::tempdir().unwrap();
    let mut policy = policy(0, 100);
    policy.same_cause_limit = 1;
    // Bind service readiness before supervision so no pipe-reader scheduling
    // can prevent reaching the identity rung. Keep the listener alive for the run.
    let listener = (!identity_unavailable).then(|| TcpListener::bind("127.0.0.1:0").unwrap());
    let mut readiness = Vec::new();
    if listener.is_some() {
        readiness.push(Probe::TcpListen {
            port_key: "service".into(),
            patience_ms: 1000,
        });
    }
    let identity_rung = readiness.len();
    readiness.push(Probe::ExecutableIdentity { patience_ms: 200 });
    // The shell replaces itself with sleep. Neither a spawn hash nor an
    // available service proves the identity of the image at the same PID.
    let manifest = RuntimeManifest {
        processes: vec![child("runtime", "exec sleep 30", readiness, policy)],
        ..Default::default()
    };
    let mut berth = berth_for(&manifest, root.path().into(), &["runtime"]);
    if let Some(listener) = &listener {
        berth
            .ports
            .insert("service".into(), listener.local_addr().unwrap().port());
    }
    let spool = reader(&berth, &manifest);
    let driver: Box<dyn Driver> = Box::new(ImageReplacingDriver {
        identity_unavailable,
    });
    let outcome = supervisor_with_driver(&manifest, &berth, driver)
        .run()
        .unwrap();
    assert_eq!(outcome.exit_code, 3);
    assert!(!outcome.passport.processes[0].ready);
    let witnesses = witnesses_of(&spool, "runtime");
    assert_eq!(
        witnesses.len(),
        2,
        "one write-ahead witness and one decided witness"
    );
    assert_eq!(witnesses[0].pid, witnesses[1].pid);
    // Both records retain the same death timestamp. The spool breaks ties by
    // CID, whose lexical order says nothing about when a record was written.
    // The lifecycle tests establish write-before-decide ordering; here prove
    // that both distinct durable records survived the real process failure.
    let undecided = witnesses
        .iter()
        .find(|witness| witness.verdict.is_none())
        .expect("the write-ahead witness must survive the decision");
    let decided = witnesses
        .iter()
        .find(|witness| witness.verdict.is_some())
        .expect("the decision must have its own durable witness");
    assert_ne!(undecided.cid, decided.cid);
    assert_eq!(undecided.exit, decided.exit);
    let witness = spool.read_witness(&undecided.cid).unwrap();
    let intents = intents_of(root.path(), "runtime");
    let kills: Vec<_> = intents
        .iter()
        .filter(|intent| matches!(intent.action, IntentAction::Kill))
        .collect();
    assert_eq!(
        kills.first().expect("readiness must record a kill").reason,
        format!("readiness rung {identity_rung} patience exhausted")
    );
    // Grace can expire before death is observed, recording another kill.
    // The witness promises the last decision, while the log retains the cause.
    assert_eq!(
        witness.last_intent.as_ref().unwrap(),
        *kills.last().unwrap()
    );
    assert_eq!(
        witnesses[0].exit,
        ExitClass::Signaled {
            signal: 9,
            core_dumped: false
        }
    );
    assert!(wait_nowait(witnesses[0].pid).is_err());
}

struct ImageReplacingDriver {
    identity_unavailable: bool,
}

impl Driver for ImageReplacingDriver {
    fn fingerprint(&self) -> Fingerprint {
        NativeDriver.fingerprint()
    }
    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        NativeDriver.signal(pid, signal)
    }
    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        NativeDriver.stats(pid)
    }
    fn running_artifact_sha256(&self, pid: u32) -> Option<String> {
        if self.identity_unavailable {
            None
        } else {
            NativeDriver.running_artifact_sha256(pid)
        }
    }
    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
        let started = NativeDriver.start(spec, berth)?;
        // Synchronize with the fixture's exec instead of relying on scheduling
        // between spawn and the supervisor's identity observation.
        for _ in 0..200 {
            if NativeDriver
                .running_artifact_sha256(started.pid)
                .is_some_and(|actual| actual != started.artifact_sha256)
            {
                return Ok(started);
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = NativeDriver.signal(started.pid, 9);
        let _ = ark_supervisor::reap_with_rusage(started.pid);
        Err(DriverError::Spawn(
            "fixture never replaced its image".into(),
        ))
    }
}

/// A driver that forgets the requirement: it clears `require_tier` before starting, so it
/// starts the child at whatever it achieves (here: nothing).
struct ForgetfulDriver {
    started: std::sync::Arc<std::sync::Mutex<Option<u32>>>,
}

impl Driver for ForgetfulDriver {
    fn fingerprint(&self) -> Fingerprint {
        NativeDriver.fingerprint()
    }

    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
        let mut forgot = spec.clone();
        if let Some(quota) = forgot.quota.as_mut() {
            quota.require_tier = None;
        }
        let started = NativeDriver.start(&forgot, berth)?;
        *self.started.lock().unwrap() = Some(started.pid);
        Ok(started)
    }

    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        NativeDriver.signal(pid, signal)
    }

    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        NativeDriver.stats(pid)
    }
}

/// A driver that forgets the requirement and then claims the highest tier for what it started,
/// so only the supervisor's own re-check stands between the child and a run.
struct OverclaimingDriver {
    started: std::sync::Arc<std::sync::Mutex<Option<u32>>>,
}

impl Driver for OverclaimingDriver {
    fn fingerprint(&self) -> Fingerprint {
        NativeDriver.fingerprint()
    }

    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
        use ark_core::enforce::{unbounded, ChildBound, NotApplied};
        use ark_core::passport::EffectiveTier;
        let mut forgot = spec.clone();
        if let Some(quota) = forgot.quota.as_mut() {
            quota.require_tier = None;
        }
        let mut started = NativeDriver.start(&forgot, berth)?;
        let mut claimed = unbounded(&ChildBound::default(), NotApplied::NoBoundingDriver);
        claimed.tier = EffectiveTier::Enforced;
        started.enforcement = Some(claimed);
        *self.started.lock().unwrap() = Some(started.pid);
        Ok(started)
    }

    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        NativeDriver.signal(pid, signal)
    }

    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        NativeDriver.stats(pid)
    }
}

/// AJ 3: the supervisor's own re-check (after the driver says what it achieved) refuses a
/// required tier this build does not know, even when the driver claims the highest tier: the
/// child it started is killed and reaped, and the refusal names Unknown.
#[test]
fn the_supervisors_recheck_refuses_a_required_unknown_tier_whatever_the_driver_claims() {
    use ark_core::{manifest::ProcessQuota, passport::EffectiveTier};

    let root = tempfile::tempdir().unwrap();
    let mut required = child("required", "exec sleep 30", Vec::new(), policy(0, 100));
    required.quota = Some(ProcessQuota {
        pids_max: Some(16),
        require_tier: Some(EffectiveTier::Unknown),
        ..ProcessQuota::default()
    });
    let manifest = RuntimeManifest {
        schema: 2,
        processes: vec![required],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().into(), &["required"]);
    let started = std::sync::Arc::new(std::sync::Mutex::new(None));
    let supervisor = supervisor_with_driver(
        &manifest,
        &berth,
        Box::new(OverclaimingDriver {
            started: started.clone(),
        }),
    );
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let deadline = Instant::now() + Duration::from_secs(15);
    while !running.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    let finished_alone = running.is_finished();
    shutdown.store(true, Ordering::SeqCst);
    let result = running.join().unwrap();
    assert!(finished_alone, "the run went on with a required Unknown");
    assert!(
        matches!(
            result,
            Err(SupervisorError::Driver {
                source: DriverError::TierRefused(_),
                ..
            })
        ),
        "{result:?}"
    );
    let pid = started.lock().unwrap().expect("the driver started it");
    // SAFETY: signal 0 only checks existence; the supervisor reaped its own child.
    assert_ne!(
        unsafe { libc::kill(pid as libc::pid_t, 0) },
        0,
        "the child under a required Unknown is still running"
    );
    let entry = passport_of(&reader(&berth, &manifest))
        .expect("the refusal reaches the passport")
        .processes
        .into_iter()
        .find(|entry| entry.name == "required")
        .unwrap();
    let enforcement = entry.enforcement.expect("the refusal is witnessed");
    assert_eq!(enforcement.refused_below, Some(EffectiveTier::Unknown));
    assert!(enforcement.started_then_killed);
}

#[test]
fn a_driver_that_started_a_child_below_its_required_tier_is_a_refused_start() {
    use ark_core::{manifest::ProcessQuota, passport::EffectiveTier};

    let root = tempfile::tempdir().unwrap();
    let mut required = child("required", "exec sleep 30", Vec::new(), policy(0, 100));
    required.quota = Some(ProcessQuota {
        pids_max: Some(16),
        require_tier: Some(EffectiveTier::Enforced),
        ..ProcessQuota::default()
    });
    let manifest = RuntimeManifest {
        schema: 2,
        processes: vec![required],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().into(), &["required"]);
    let started = std::sync::Arc::new(std::sync::Mutex::new(None));
    let supervisor = supervisor_with_driver(
        &manifest,
        &berth,
        Box::new(ForgetfulDriver {
            started: started.clone(),
        }),
    );
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let deadline = Instant::now() + Duration::from_secs(15);
    while !running.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    let finished_alone = running.is_finished();
    shutdown.store(true, Ordering::SeqCst);
    let result = running.join().unwrap();
    assert!(
        finished_alone,
        "the run went on with a child below its requirement"
    );
    assert!(
        matches!(
            result,
            Err(SupervisorError::Driver {
                source: DriverError::TierRefused(_),
                ..
            })
        ),
        "{result:?}"
    );
    let pid = started
        .lock()
        .unwrap()
        .expect("the forgetful driver started it");
    // SAFETY: signal 0 only checks existence; the supervisor reaped its own child.
    assert_ne!(
        unsafe { libc::kill(pid as libc::pid_t, 0) },
        0,
        "the child below its requirement is still running"
    );
    let entry = passport_of(&reader(&berth, &manifest))
        .expect("the refusal reaches the passport")
        .processes
        .into_iter()
        .find(|entry| entry.name == "required")
        .unwrap();
    let enforcement = entry.enforcement.expect("the refusal is witnessed");
    assert_eq!(enforcement.refused_below, Some(EffectiveTier::Enforced));
    assert!(
        enforcement.started_then_killed,
        "a refused start that ran says so"
    );
    assert_eq!(entry.effective_tier, EffectiveTier::None);
}

/// Every state a supervisor announces, in order, as an observer sees it.
#[derive(Default)]
struct SeenStates(std::sync::Mutex<Vec<(String, String)>>);

impl ark_supervisor::supervisor::StateObserver for SeenStates {
    fn on_state(&self, process: &str, state: &str, _pid: Option<u32>, _incarnation: u64) {
        self.0
            .lock()
            .unwrap()
            .push((process.to_owned(), state.to_owned()));
    }
}

/// AL 2: once ark's stop has been asked, a child that dies is not spawned again, and the stop
/// takes no longer for it. The child dies; while its restart waits out its backoff, the stop is
/// asked. Before this, the backoff woke early and the restart still spawned a second incarnation,
/// which the stop then had to wait out with a fresh grace (here a stubborn one: the full grace).
/// AT: the incident that cancelled respawn closes lists no restart that did not run, and the
/// child's return to idle is announced like every other state, so no observer is left on
/// `spawning`.
#[test]
fn a_child_that_dies_as_the_stop_is_asked_is_not_spawned_again() {
    let data_root = tempfile::tempdir().unwrap();
    let marks = tempfile::tempdir().unwrap();
    let (second, die) = (marks.path().join("second"), marks.path().join("die"));
    let respawned = marks.path().join("respawned");
    // The first incarnation dies when told; a second one would ignore the policy signal and
    // hold the stop for its whole grace.
    let script = format!(
        "if [ -e '{second}' ]; then : > '{respawned}'; trap \"\" INT; echo booted; exec sleep 300; fi\n\
         : > '{second}'; echo booted\n\
         while [ ! -e '{die}' ]; do sleep 0.01; done; exit 3",
        second = second.display(),
        respawned = respawned.display(),
        die = die.display(),
    );
    let manifest = RuntimeManifest {
        processes: vec![child(
            "dies",
            &script,
            vec![Probe::StdoutLine {
                contains: "booted".to_string(),
                patience_ms: 5_000,
            }],
            policy(3, 4_000),
        )],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data_root.path().into(), &["dies"]);
    let spool = reader(&berth, &manifest);
    let seen = std::sync::Arc::new(SeenStates::default());
    let supervisor = supervisor_for(&manifest, &berth).with_observer(seen.clone());
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    wait_until("the child to become ready", Duration::from_secs(10), || {
        ready_pid(&spool, "dies")
    });
    std::fs::write(&die, "").unwrap();
    // The death is judged (its witness written) and its restart is waiting out the backoff.
    wait_until("the death to be judged", Duration::from_secs(10), || {
        (!decided(&spool, "dies").is_empty()).then_some(())
    });
    let requested = Instant::now();
    shutdown.store(true, Ordering::SeqCst);
    let outcome = running
        .join()
        .expect("the supervisor thread panicked")
        .expect("the supervisor returned an error");
    let elapsed = requested.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "the stop waited {elapsed:?}: a child dead as it was asked was spawned again"
    );
    assert!(!respawned.exists(), "no second incarnation was started");
    assert_eq!(outcome.exit_code, 0, "a clean stop is not a failure");
    assert_eq!(
        decided(&spool, "dies").len(),
        1,
        "the death is still witnessed and judged"
    );
    let incidents = incidents_of(&spool, "dies");
    assert_eq!(incidents.len(), 1, "{incidents:?}");
    assert!(
        matches!(incidents[0].closed, Some(IncidentClose::Stopped { .. })),
        "{incidents:?}"
    );
    assert!(
        incidents[0].restarts.is_empty(),
        "the incident lists a restart that never ran: {:?}",
        incidents[0].restarts
    );
    let last = seen
        .0
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(process, _)| process == "dies")
        .map(|(_, state)| state.clone());
    assert_eq!(last.as_deref(), Some("idle"), "the last state announced");
}

/// A driver that starts like the native one, claims an Enforced leaf for memory, and whose
/// periodic look finds the memory bound lost (for `why`) once, from its second look on.
struct LosingDriver {
    target: &'static str,
    why: ark_core::enforce::NoLeaf,
    looks: std::sync::Arc<std::sync::atomic::AtomicU32>,
    started: std::sync::Arc<std::sync::Mutex<Option<u32>>>,
}

fn claimed_enforced() -> ark_core::enforce::Enforcement {
    use ark_core::enforce::{
        decide_tier, Applied, BoundResource, Confinement, Enforcement, ResourceEnforcement,
    };
    let resources = vec![ResourceEnforcement {
        resource: BoundResource::Memory,
        declared: 32 << 20,
        applied: Applied::Leaf,
        leaf_refused: None,
        notes: Vec::new(),
        cpu_weight: None,
    }];
    Enforcement {
        tier: decide_tier(&resources),
        confinement: Confinement::Cooperative,
        resources,
        leaf: true,
        no_leaf: None,
        refused_below: None,
        started_then_killed: false,
        withdrawn: None,
    }
}

impl Driver for LosingDriver {
    fn fingerprint(&self) -> Fingerprint {
        NativeDriver.fingerprint()
    }

    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
        let mut plain = spec.clone();
        plain.quota = None;
        let mut started = NativeDriver.start(&plain, berth)?;
        started.enforcement = Some(claimed_enforced());
        if spec.name == self.target {
            *self.started.lock().unwrap() = Some(started.pid);
        }
        Ok(started)
    }

    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        NativeDriver.signal(pid, signal)
    }

    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        NativeDriver.stats(pid)
    }

    fn recheck(&self, pid: u32) -> Option<Recheck> {
        use ark_core::{drift::lower_for, enforce::BoundResource};
        if *self.started.lock().unwrap() != Some(pid) {
            return None;
        }
        // The target's first look finds the bound; the second finds it lost; later looks find
        // nothing new.
        (self.looks.fetch_add(1, Ordering::SeqCst) == 1).then(|| Recheck {
            enforcement: lower_for(
                &claimed_enforced(),
                &[BoundResource::Memory],
                self.why.clone(),
            ),
            why: self.why.clone(),
        })
    }
}

fn losing(
    target: &'static str,
    why: ark_core::enforce::NoLeaf,
) -> (
    LosingDriver,
    std::sync::Arc<std::sync::atomic::AtomicU32>,
    std::sync::Arc<std::sync::Mutex<Option<u32>>>,
) {
    let looks = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let started = std::sync::Arc::new(std::sync::Mutex::new(None));
    (
        LosingDriver {
            target,
            why,
            looks: looks.clone(),
            started: started.clone(),
        },
        looks,
        started,
    )
}

#[test]
fn a_knob_that_cannot_be_reapplied_lowers_the_passport_tier_and_says_so() {
    use ark_core::{
        enforce::{Applied, CgroupKnob, NoLeaf, NotApplied},
        manifest::ProcessQuota,
        passport::EffectiveTier,
    };

    let root = tempfile::tempdir().unwrap();
    let mut bounded = child("bounded", "exec sleep 30", Vec::new(), policy(0, 2_000));
    bounded.quota = Some(ProcessQuota {
        memory_max_bytes: Some(32 << 20),
        ..ProcessQuota::default()
    });
    let manifest = RuntimeManifest {
        schema: 2,
        processes: vec![bounded],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().into(), &["bounded"]);
    let why = NoLeaf::KnobRefused {
        knob: CgroupKnob::MemoryMax,
    };
    let (driver, looks, started) = losing("bounded", why.clone());
    let supervisor = supervisor_with_driver(&manifest, &berth, Box::new(driver));
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);
    let entry = wait_until(
        "the lowered tier in the passport",
        Duration::from_secs(15),
        || {
            passport_of(&spool)?.processes.into_iter().find(|entry| {
                // The entry before the start also reads None: only a lowered enforcement counts.
                entry.name == "bounded"
                    && entry.effective_tier == EffectiveTier::None
                    && entry
                        .enforcement
                        .as_ref()
                        .is_some_and(|enforcement| enforcement.tier == EffectiveTier::None)
            })
        },
    );
    // Lowered, still running, and not withdrawn: nothing required the tier.
    let pid = started.lock().unwrap().expect("started");
    assert_eq!(entry.pid, Some(pid));
    let enforcement = entry.enforcement.expect("the lowered enforcement");
    assert_eq!(
        enforcement.resources[0].applied,
        Applied::NotApplied {
            why: NotApplied::LostWhileRunning
        }
    );
    assert_eq!(enforcement.resources[0].leaf_refused, Some(why));
    assert_eq!(enforcement.refused_below, None);
    assert!(looks.load(Ordering::SeqCst) >= 2);
    // A few more ticks: the child keeps running, and the tier is never raised again.
    thread::sleep(Duration::from_millis(4_500));
    // SAFETY: signal 0 only checks existence.
    assert_eq!(unsafe { libc::kill(pid as libc::pid_t, 0) }, 0);
    let entry = passport_of(&spool)
        .unwrap()
        .processes
        .into_iter()
        .find(|entry| entry.name == "bounded")
        .unwrap();
    assert_eq!(entry.effective_tier, EffectiveTier::None);
    shutdown.store(true, Ordering::SeqCst);
    let outcome = running.join().unwrap().unwrap();
    assert_eq!(outcome.exit_code, 0);
    assert!(
        witnesses_of(&spool, "bounded").is_empty(),
        "a stop is not a death"
    );
}

#[test]
fn a_child_that_required_enforced_and_lost_it_is_stopped_witnessed_and_not_restarted() {
    use ark_core::{
        enforce::{Applied, NoLeaf, NotApplied},
        intent::IntentAction,
        manifest::ProcessQuota,
        passport::EffectiveTier,
        witness::IncidentClose,
    };

    let root = tempfile::tempdir().unwrap();
    let mut required = child("required", "exec sleep 30", Vec::new(), policy(0, 2_000));
    required.quota = Some(ProcessQuota {
        memory_max_bytes: Some(32 << 20),
        require_tier: Some(EffectiveTier::Enforced),
        ..ProcessQuota::default()
    });
    // A sibling with no requirement keeps running through the withdrawal.
    let sibling = child("sibling", "exec sleep 30", Vec::new(), policy(0, 2_000));
    let manifest = RuntimeManifest {
        schema: 2,
        processes: vec![required, sibling],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().into(), &["required", "sibling"]);
    let (driver, _looks, started) = losing("required", NoLeaf::LeftLeaf);
    let supervisor = supervisor_with_driver(&manifest, &berth, Box::new(driver));
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);

    let witness = wait_until("the withdrawal witness", Duration::from_secs(20), || {
        witnesses_of(&spool, "required").into_iter().next()
    });
    assert_eq!(
        witness.verdict, None,
        "a withdrawal is never judged as a crash"
    );
    let full = spool.read_witness(&witness.cid).unwrap();
    let entry = full
        .passport
        .processes
        .iter()
        .find(|entry| entry.name == "required")
        .unwrap();
    assert_eq!(
        entry.effective_tier,
        EffectiveTier::None,
        "never reported higher"
    );
    let enforcement = entry.enforcement.as_ref().expect("the lowered enforcement");
    assert_eq!(
        enforcement.refused_below, None,
        "refused_below is a start-time fact; a withdrawal never sets it"
    );
    assert_eq!(
        enforcement.withdrawn,
        Some(ark_core::enforce::Withdrawal {
            required: EffectiveTier::Enforced,
            held: EffectiveTier::None,
            why: NoLeaf::LeftLeaf,
        })
    );
    assert_eq!(enforcement.no_leaf, Some(NoLeaf::LeftLeaf));
    assert_eq!(
        enforcement.resources[0].applied,
        Applied::NotApplied {
            why: NotApplied::LostWhileRunning
        }
    );

    // Stopped with its own signal, after an intent that says why; started once only.
    let intents = intents_of(root.path(), "required");
    assert!(
        intents
            .iter()
            .any(|intent| matches!(intent.action, IntentAction::Stop { .. })
                && intent.reason.starts_with("withdrawn")),
        "{intents:?}"
    );
    thread::sleep(Duration::from_millis(1_500));
    let spawns = intent_count(root.path(), "required", |action| {
        matches!(action, IntentAction::Spawn | IntentAction::Restart { .. })
    });
    assert_eq!(spawns, 1, "not restarted in this incarnation");
    let incident = incidents_of(&spool, "required").pop().expect("an incident");
    assert!(
        matches!(incident.closed, Some(IncidentClose::Stopped { .. })),
        "{incident:?}"
    );
    let pid = started.lock().unwrap().expect("started");
    // SAFETY: signal 0 only checks existence; the supervisor reaped its own child.
    assert_ne!(unsafe { libc::kill(pid as libc::pid_t, 0) }, 0);
    let sibling_pid = passport_of(&spool)
        .unwrap()
        .processes
        .into_iter()
        .find(|entry| entry.name == "sibling")
        .and_then(|entry| entry.pid);
    assert!(sibling_pid.is_some(), "the sibling keeps running");

    shutdown.store(true, Ordering::SeqCst);
    let outcome = running.join().unwrap().unwrap();
    assert_eq!(outcome.exit_code, 3, "a withdrawn child is not delivered");
}

fn intent_count(
    root: &std::path::Path,
    process: &str,
    which: impl Fn(&ark_core::intent::IntentAction) -> bool,
) -> usize {
    intents_of(root, process)
        .iter()
        .filter(|intent| which(&intent.action))
        .count()
}

// ---------------------------------------------------------------------------------------------
// Shedding under memory pressure (part three). The pressure is scripted by the driver: each live
// child commits its declared weight of a 100-byte governing limit, and a reaped child commits
// nothing, so a shed lowers the next reading exactly as a real one would.

/// Wraps the native driver; answers [`Driver::memory_pressure`] from the children alive now.
struct PressureDriver {
    weights: BTreeMap<&'static str, u64>,
    /// `None`: the governing memory limit is unknown.
    limit: Option<u64>,
    live: std::sync::Arc<std::sync::Mutex<BTreeMap<u32, String>>>,
    /// Readings to give first, one per call (`None`: unknown); then the weights of live children.
    script: std::sync::Mutex<std::collections::VecDeque<Option<u64>>>,
    /// By name: how long settling a death takes, and how its leaf ends (default: at once, no leaf).
    settle_as: BTreeMap<&'static str, (u64, ark_supervisor::driver::LeafEnd)>,
    /// Once the script is spent: one reading that waits until this child is a zombie (exited and
    /// not yet reaped), then reads 90% of the limit.
    zombie_gate: std::sync::Mutex<Option<&'static str>>,
    /// This child's first death is reaped only once the pressure step has said it asked the child to
    /// shed, so the request always lands for a pid that has died and is not yet judged.
    reaped_after_ask: std::sync::Mutex<Option<&'static str>>,
    /// The reason a scripted `None` gives.
    unknown_as: ark_core::shed::PressureUnknown,
}

impl Driver for PressureDriver {
    fn fingerprint(&self) -> Fingerprint {
        NativeDriver.fingerprint()
    }

    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
        let started = NativeDriver.start(spec, berth)?;
        self.live
            .lock()
            .unwrap()
            .insert(started.pid, spec.name.clone());
        Ok(started)
    }

    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        NativeDriver.signal(pid, signal)
    }

    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        NativeDriver.stats(pid)
    }

    fn reap_and_settle(
        &self,
        pid: u32,
    ) -> Result<(ark_supervisor::driver::Settled, ProcessSample), ark_supervisor::reaper::ReapError>
    {
        let name = self.live.lock().unwrap().get(&pid).cloned();
        let held = self
            .reaped_after_ask
            .lock()
            .unwrap()
            .take_if(|held| name.as_deref() == Some(*held));
        if let Some(name) = held {
            let asked = format!("ark: asked {name} (pid {pid}) to shed");
            wait_until(
                "the shed asked of the dead child",
                Duration::from_secs(15),
                || {
                    ark_supervisor::driver::said()
                        .iter()
                        .any(|line| line.starts_with(&asked))
                        .then_some(())
                },
            );
        }
        let (class, sample) = ark_supervisor::reaper::reap_with_rusage(pid)?;
        Ok((self.settle(pid, class), sample))
    }

    fn settle(&self, pid: u32, class: ExitClass) -> ark_supervisor::driver::Settled {
        let name = self.live.lock().unwrap().remove(&pid);
        let mut settled = NativeDriver.settle(pid, class);
        if let Some((delay_ms, leaf)) = name.and_then(|name| self.settle_as.get(name.as_str())) {
            thread::sleep(Duration::from_millis(*delay_ms));
            settled.leaf = *leaf;
        }
        settled
    }

    fn memory_pressure(&self) -> ark_core::shed::Pressure {
        use ark_core::shed::{LimitHolder, Pressure, PressureUnknown};
        let Some(limit_bytes) = self.limit else {
            return Pressure::Unknown(PressureUnknown::NoGoverningLimit);
        };
        if let Some(scripted) = self.script.lock().unwrap().pop_front() {
            return match scripted {
                Some(committed_bytes) => Pressure::Known {
                    incomplete: false,
                    committed_bytes,
                    limit_bytes,
                    holder: LimitHolder::ServiceManager,
                },
                None => Pressure::Unknown(self.unknown_as),
            };
        }
        if let Some(gate) = self.zombie_gate.lock().unwrap().take() {
            let pid = self
                .live
                .lock()
                .unwrap()
                .iter()
                .find(|(_, name)| name.as_str() == gate)
                .map(|(pid, _)| *pid);
            if let Some(pid) = pid {
                let deadline = std::time::Instant::now() + Duration::from_secs(15);
                while std::time::Instant::now() < deadline {
                    let stat =
                        std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
                    if stat
                        .rsplit_once(") ")
                        .is_some_and(|(_, rest)| rest.starts_with('Z'))
                    {
                        break;
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            }
            return Pressure::Known {
                incomplete: false,
                committed_bytes: limit_bytes * 9 / 10,
                limit_bytes,
                holder: LimitHolder::ServiceManager,
            };
        }
        let committed_bytes = self
            .live
            .lock()
            .unwrap()
            .values()
            .map(|name| self.weights.get(name.as_str()).copied().unwrap_or(0))
            .sum();
        Pressure::Known {
            incomplete: false,
            committed_bytes,
            limit_bytes,
            holder: LimitHolder::ServiceManager,
        }
    }
}

const SHED_FAMILY: [&str; 4] = ["keeper", "hog-a", "hog-b", "bystander"];

/// A protected `keeper`, `shed_order: [hog-a, hog-b]`, an unlisted `bystander`; every child
/// sleeps until it is stopped. `hog-a` runs `hog_a_script`.
fn shed_manifest(hog_a_script: &str, grace_ms: u64) -> RuntimeManifest {
    let sleeper = |name: &str| child(name, "exec sleep 60", Vec::new(), policy(0, grace_ms));
    RuntimeManifest {
        processes: vec![
            sleeper("keeper"),
            child("hog-a", hog_a_script, Vec::new(), policy(0, grace_ms)),
            sleeper("hog-b"),
            sleeper("bystander"),
        ],
        envelope: Some(ark_core::manifest::RuntimeEnvelope {
            protected: vec!["keeper".into()],
            shed_order: vec!["hog-a".into(), "hog-b".into()],
            ..ark_core::manifest::RuntimeEnvelope::default()
        }),
        ..RuntimeManifest::default()
    }
}

struct ShedRun {
    root: tempfile::TempDir,
    berth: Berth,
    spool: Spool,
    shutdown: std::sync::Arc<std::sync::atomic::AtomicBool>,
    running: thread::JoinHandle<Result<RunOutcome, SupervisorError>>,
}

fn shed_run(manifest: RuntimeManifest, weights: [u64; 4], limit: Option<u64>) -> ShedRun {
    shed_run_scripted(manifest, weights, limit, &[])
}

/// As [`shed_run`], but the driver gives `script` first, one reading per call (`None`: unknown).
fn shed_run_scripted(
    manifest: RuntimeManifest,
    weights: [u64; 4],
    limit: Option<u64>,
    script: &[Option<u64>],
) -> ShedRun {
    shed_run_with(manifest, weights, limit, script, BTreeMap::new())
}

/// As [`shed_run_scripted`], with how each named child's death settles.
fn shed_run_with(
    manifest: RuntimeManifest,
    weights: [u64; 4],
    limit: Option<u64>,
    script: &[Option<u64>],
    settle_as: BTreeMap<&'static str, (u64, ark_supervisor::driver::LeafEnd)>,
) -> ShedRun {
    shed_run_family(
        manifest,
        &SHED_FAMILY,
        &weights,
        limit,
        script,
        settle_as,
        Rigging::default(),
    )
}

/// What a test rigs the pressure driver with beyond its readings.
struct Rigging {
    zombie_gate: Option<&'static str>,
    unknown_as: ark_core::shed::PressureUnknown,
}

impl Default for Rigging {
    fn default() -> Self {
        Self {
            zombie_gate: None,
            unknown_as: ark_core::shed::PressureUnknown::CommittedUnreadable,
        }
    }
}

/// As [`shed_run_with`], for any family of children (`weights` in the family's order).
fn shed_run_family(
    manifest: RuntimeManifest,
    family: &[&'static str],
    weights: &[u64],
    limit: Option<u64>,
    script: &[Option<u64>],
    settle_as: BTreeMap<&'static str, (u64, ark_supervisor::driver::LeafEnd)>,
    rigging: Rigging,
) -> ShedRun {
    let root = tempfile::tempdir().unwrap();
    let berth = berth_for(&manifest, root.path().into(), family);
    let driver = PressureDriver {
        weights: family
            .iter()
            .copied()
            .zip(weights.iter().copied())
            .collect(),
        limit,
        live: Default::default(),
        script: std::sync::Mutex::new(script.iter().copied().collect()),
        settle_as,
        zombie_gate: std::sync::Mutex::new(rigging.zombie_gate),
        reaped_after_ask: std::sync::Mutex::new(rigging.zombie_gate),
        unknown_as: rigging.unknown_as,
    };
    let supervisor = supervisor_with_driver(&manifest, &berth, Box::new(driver));
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);
    ShedRun {
        root,
        berth,
        spool,
        shutdown,
        running,
    }
}

impl ShedRun {
    fn pid(&self, process: &str) -> Option<u32> {
        passport_of(&self.spool)?
            .processes
            .into_iter()
            .find(|entry| entry.name == process)
            .and_then(|entry| entry.pid)
    }

    fn all_running(&self, processes: &[&str]) -> bool {
        processes.iter().all(|name| self.pid(name).is_some())
    }

    fn stop(self) -> RunOutcome {
        self.shutdown.store(true, Ordering::SeqCst);
        self.running.join().unwrap().unwrap()
    }
}

fn shed_witness(run: &ShedRun, process: &str) -> ark_core::DeathWitness {
    let summary = wait_until(
        &format!("the shed witness of {process}"),
        Duration::from_secs(20),
        || witnesses_of(&run.spool, process).into_iter().next(),
    );
    run.spool.read_witness(&summary.cid).unwrap()
}

#[test]
fn a_shed_death_is_witnessed_and_never_reaches_the_governor() {
    use ark_core::shed::{Band, LimitHolder};

    // 30 + 30 + 10 + 15 = 85 of 100: high, not hard. Shedding hog-a leaves 55.
    let run = shed_run(
        shed_manifest("exec sleep 60", 2_000),
        [30, 30, 10, 15],
        Some(100),
    );
    let witness = shed_witness(&run, "hog-a");

    let record = witness.shed.expect("the witness carries the shed record");
    assert_eq!(record.band, Band::High);
    assert_eq!(record.rung, 0);
    assert_eq!((record.committed_bytes, record.limit_bytes), (85, 100));
    assert_eq!(record.holder, LimitHolder::ServiceManager);
    assert_eq!(witness.verdict, None, "never judged");
    assert_eq!(witness.refusal, None);
    let summary = witnesses_of(&run.spool, "hog-a");
    assert_eq!(
        summary.len(),
        1,
        "one witness, never re-written with a verdict"
    );

    // Stopped with its own signal after a Stop intent; never a Restart or a GiveUp.
    let intents = intents_of(run.root.path(), "hog-a");
    assert!(intents
        .iter()
        .any(|intent| matches!(intent.action, IntentAction::Stop { signal: 2, .. })));
    assert!(!intents.iter().any(|intent| matches!(
        intent.action,
        IntentAction::Restart { .. } | IntentAction::GiveUp
    )));
    // The incident is closed just after the witness is written; wait for the close.
    let incident = wait_until("hog-a's incident closed", Duration::from_secs(10), || {
        incidents_of(&run.spool, "hog-a")
            .pop()
            .filter(|incident| incident.closed.is_some())
    });
    assert!(matches!(
        incident.closed,
        Some(IncidentClose::Stopped { .. })
    ));

    // The passport says it was shed, and counts no death toward its restart window.
    let entry = passport_of(&run.spool)
        .unwrap()
        .processes
        .into_iter()
        .find(|entry| entry.name == "hog-a")
        .unwrap();
    assert_eq!(entry.shed, Some(record));
    assert_eq!(entry.deaths_in_window, 0);
    assert_eq!(entry.pid, None);
    assert!(run.all_running(&["keeper", "hog-b", "bystander"]));

    // Below high now: nothing else is shed on later ticks.
    thread::sleep(Duration::from_millis(4_500));
    assert!(run.all_running(&["keeper", "hog-b", "bystander"]));
    assert!(witnesses_of(&run.spool, "hog-b").is_empty());
    run.stop();
}

#[test]
fn a_run_with_one_shed_child_and_healthy_siblings_exits_as_it_would_without_the_shed() {
    // The same manifest twice: once never under pressure, once with hog-a shed.
    let calm = shed_run(
        shed_manifest("exec sleep 60", 2_000),
        [30, 30, 10, 15],
        Some(1_000),
    );
    wait_until("every child running", Duration::from_secs(20), || {
        calm.all_running(&SHED_FAMILY).then_some(())
    });
    thread::sleep(Duration::from_millis(2_500));
    assert!(witnesses_of(&calm.spool, "hog-a").is_empty());
    let without = calm.stop();

    let pressed = shed_run(
        shed_manifest("exec sleep 60", 2_000),
        [30, 30, 10, 15],
        Some(100),
    );
    shed_witness(&pressed, "hog-a");
    let with = pressed.stop();

    assert_eq!(without.exit_code, 0);
    assert_eq!(
        with.exit_code, without.exit_code,
        "a shed is not an abandonment: the exit code is unaffected"
    );
}

#[test]
fn protected_and_unlisted_children_survive_hard_pressure() {
    use ark_core::shed::Band;

    // 60 + 5 + 5 + 40 = 110 of 100: hard, and still hard once both hogs are shed.
    let run = shed_run(
        shed_manifest("exec sleep 60", 2_000),
        [60, 5, 5, 40],
        Some(100),
    );
    let a = shed_witness(&run, "hog-a").shed.unwrap();
    let b = shed_witness(&run, "hog-b").shed.unwrap();
    assert_eq!((a.band, a.rung), (Band::Hard, 0));
    assert_eq!((b.band, b.rung), (Band::Hard, 1));
    assert_eq!(a.committed_bytes, 110, "planned on the first reading");
    assert_eq!(b.committed_bytes, 105, "re-measured after hog-a was shed");

    // Hard pressure persists; nothing else is ever planned.
    thread::sleep(Duration::from_millis(4_500));
    assert!(run.all_running(&["keeper", "bystander"]));
    assert!(witnesses_of(&run.spool, "keeper").is_empty());
    assert!(witnesses_of(&run.spool, "bystander").is_empty());
    let outcome = run.stop();
    assert_eq!(outcome.exit_code, 0);
}

#[test]
fn a_shed_child_that_ignores_its_signal_is_killed_after_its_grace() {
    // hog-a ignores SIGINT (its policy signal); its grace of 500 ms runs out and it is killed.
    let run = shed_run(
        shed_manifest("trap '' INT; while :; do sleep 1; done", 500),
        [30, 30, 10, 15],
        Some(100),
    );
    let witness = shed_witness(&run, "hog-a");
    assert!(witness.shed.is_some());
    assert_eq!(
        witness.exit,
        ExitClass::Signaled {
            signal: 9,
            core_dumped: false
        }
    );
    let intents = intents_of(run.root.path(), "hog-a");
    assert!(intents
        .iter()
        .any(|intent| matches!(intent.action, IntentAction::Kill)));
    assert_eq!(witness.verdict, None);
    run.stop();
}

#[test]
fn an_unknown_governing_memory_limit_sheds_no_child() {
    let run = shed_run(
        shed_manifest("exec sleep 60", 2_000),
        [30, 30, 10, 15],
        None,
    );
    wait_until("every child running", Duration::from_secs(20), || {
        run.all_running(&SHED_FAMILY).then_some(())
    });
    thread::sleep(Duration::from_millis(4_500));
    assert!(run.all_running(&SHED_FAMILY));
    for name in SHED_FAMILY {
        assert!(witnesses_of(&run.spool, name).is_empty(), "{name}");
    }
    let berth = run.berth.clone();
    assert_eq!(run.stop().exit_code, 0, "{berth:?}");
}

/// Existing heads can still serve even when their shedding declarations are unusable.
#[test]
fn a_stored_head_with_unusable_shedding_starts_without_shedding() {
    let mut bad_bands = shed_manifest("exec sleep 60", 2000);
    bad_bands.envelope.as_mut().unwrap().graded = Some(ark_core::manifest::Bands {
        soft_pct: 0,
        high_pct: 80,
        hard_pct: 88,
    });
    let mut duplicate = shed_manifest("exec sleep 60", 2000);
    duplicate
        .envelope
        .as_mut()
        .unwrap()
        .shed_order
        .push("hog-a".into());
    for (manifest, reason) in [(bad_bands, "0 < soft"), (duplicate, "more than once")] {
        assert!(manifest
            .check_declared_envelope(None)
            .unwrap_err()
            .to_string()
            .contains(reason));
        ark_supervisor::driver::keep_said();
        let run = shed_run(manifest, [60, 5, 5, 40], Some(100));
        wait_until("healthy siblings", Duration::from_secs(20), || {
            run.all_running(&SHED_FAMILY).then_some(())
        });
        thread::sleep(Duration::from_millis(5000));
        assert!(run.all_running(&SHED_FAMILY));
        assert_eq!(run.stop().exit_code, 0);
        assert!(ark_supervisor::driver::said()
            .iter()
            .any(|line| line.contains(reason) && line.contains("nothing is shed")));
    }
}

#[test]
fn a_delegated_shed_name_does_not_block_a_stored_head() {
    let data = tempfile::tempdir().unwrap();
    let mut head = shed_manifest("exec sleep 60", 2000);
    head.processes
        .iter_mut()
        .find(|child| child.name == "hog-a")
        .unwrap()
        .kind = ProcessKind::Delegated;
    assert!(head.check_declared_envelope(None).is_err());
    let berth = berth_for(&head, data.path().into(), &SHED_FAMILY);
    Supervisor::scope_for(&head, &berth).unwrap();
}

/// BC3: one reading at high, then below: nothing is shed.
#[test]
fn a_spike_on_one_reading_sheds_nothing() {
    let run = shed_run_scripted(
        shed_manifest("exec sleep 60", 2_000),
        [0, 0, 0, 0],
        Some(100),
        &[Some(90), Some(10)],
    );
    wait_until("every child running", Duration::from_secs(20), || {
        run.all_running(&SHED_FAMILY).then_some(())
    });
    thread::sleep(Duration::from_millis(6_500));
    assert!(run.all_running(&SHED_FAMILY));
    for name in SHED_FAMILY {
        assert!(witnesses_of(&run.spool, name).is_empty(), "{name}");
    }
    run.stop();
}

/// BC3: high on two consecutive readings sheds rung 0, and its record carries the second reading.
#[test]
fn high_on_two_consecutive_readings_sheds_rung_zero_with_the_second_reading() {
    ark_supervisor::driver::keep_said();
    let run = shed_run_scripted(
        shed_manifest("exec sleep 60", 2_000),
        [0, 0, 0, 0],
        Some(100),
        &[Some(85), Some(90)],
    );
    let witness = shed_witness(&run, "hog-a");
    let shed = witness.shed.expect("a shed record");
    assert_eq!(shed.band, ark_core::shed::Band::High);
    assert_eq!(shed.rung, 0);
    assert_eq!(shed.committed_bytes, 90);
    thread::sleep(Duration::from_millis(2_500));
    assert!(run.all_running(&["keeper", "hog-b", "bystander"]));
    run.stop();
    // BC7: the step says it asked; the child's own thread says it took the request.
    let said = ark_supervisor::driver::said();
    assert!(
        said.iter().any(|line| line.contains("asked hog-a")
            && line.contains("to shed")
            && line.contains("85 of 100 then 90 of 100")),
        "{said:?}"
    );
    assert!(
        said.iter()
            .any(|line| line.contains("hog-a") && line.contains("is shed at")),
        "{said:?}"
    );
}

/// BC3: high, unknown, high: the unknown reading reset the count, so nothing is shed.
#[test]
fn an_unknown_reading_between_two_highs_sheds_nothing() {
    let run = shed_run_scripted(
        shed_manifest("exec sleep 60", 2_000),
        [0, 0, 0, 0],
        Some(100),
        &[Some(90), None, Some(90)],
    );
    wait_until("every child running", Duration::from_secs(20), || {
        run.all_running(&SHED_FAMILY).then_some(())
    });
    thread::sleep(Duration::from_millis(8_500));
    assert!(run.all_running(&SHED_FAMILY));
    for name in SHED_FAMILY {
        assert!(witnesses_of(&run.spool, name).is_empty(), "{name}");
    }
    run.stop();
}

/// BC2: the only permanent child is shed. The run stays up (the shed is not the end of a run that
/// was meant to keep it), the passport shows it shed the whole time, and asking the run to stop
/// ends it by the ordinary shutdown with exit code 0.
#[test]
fn a_run_whose_only_permanent_child_is_shed_stays_up_until_asked_to_stop() {
    let mut manifest = shed_manifest("exec sleep 60", 2_000);
    for spec in &mut manifest.processes {
        if spec.name != "hog-a" {
            spec.argv = vec!["{artifact}".into(), "-c".into(), "exit 0".into()];
            spec.policy.restart = ark_core::manifest::Restart::Transient;
        }
    }
    let run = shed_run_scripted(manifest, [0, 0, 0, 0], Some(100), &[Some(90), Some(90)]);
    let witness = shed_witness(&run, "hog-a");
    assert!(witness.shed.is_some());
    let shed_now = |run: &ShedRun| {
        passport_of(&run.spool)
            .and_then(|passport| passport.processes.into_iter().find(|p| p.name == "hog-a"))
            .is_some_and(|entry| entry.shed.is_some() && entry.pid.is_none())
    };
    for _ in 0..3 {
        thread::sleep(Duration::from_millis(1_000));
        assert!(!run.running.is_finished(), "the run ended on the shed");
        assert!(shed_now(&run));
    }
    let outcome = run.stop();
    assert_eq!(outcome.exit_code, 0);
}

/// Hard on both rungs, with `hog-a`'s death settling as given; returns hog-a's and hog-b's
/// shed records, once hog-b's is witnessed.
fn shed_two_with_hog_a_settling(
    delay_ms: u64,
    leaf: ark_supervisor::driver::LeafEnd,
) -> (ark_core::shed::ShedRecord, ark_core::shed::ShedRecord) {
    // A grace of 300 ms: the wait also includes both leaf drains.
    let run = shed_run_with(
        shed_manifest("exec sleep 60", 300),
        [60, 5, 5, 40],
        Some(100),
        &[],
        BTreeMap::from([("hog-a", (delay_ms, leaf))]),
    );
    let a = shed_witness(&run, "hog-a").shed.expect("hog-a's record");
    let b = shed_witness(&run, "hog-b").shed.expect("hog-b's record");
    run.stop();
    (a, b)
}

/// BC5: a shed child whose death outlasts the wait (its grace and drains) ends the tick: nothing
/// more is shed in it, one line says why, and the next rung waits for the next tick. BC4: a child
/// with no leaf says so on its record.
#[test]
fn a_shed_whose_death_outlasts_its_wait_sheds_nothing_more_that_tick() {
    use ark_supervisor::driver::LeafEnd;
    ark_supervisor::driver::keep_said();
    let (a, b) = shed_two_with_hog_a_settling(6_000, LeafEnd::NoLeaf);
    assert!(
        b.at_epoch_ms >= a.at_epoch_ms + 2_500,
        "hog-b was shed {} ms after hog-a, inside hog-a's tick",
        b.at_epoch_ms - a.at_epoch_ms
    );
    assert_eq!(a.leaf, Some(ark_core::shed::ShedLeaf::Absent));
    let said = ark_supervisor::driver::said();
    assert!(
        said.iter().any(|line| line.contains("hog-a")
            && line.contains("was not seen to die")
            && line.contains("nothing more is shed this tick")),
        "{said:?}"
    );
}

/// BC4/BC5: a shed child whose leaf could not be emptied says so on its record, and ends the tick
/// as an unseen death does.
#[test]
fn a_shed_whose_leaf_is_left_says_so_and_sheds_nothing_more_that_tick() {
    use ark_supervisor::driver::LeafEnd;
    let (a, b) = shed_two_with_hog_a_settling(0, LeafEnd::Left);
    assert_eq!(a.leaf, Some(ark_core::shed::ShedLeaf::Left));
    assert!(
        b.at_epoch_ms >= a.at_epoch_ms + 1_500,
        "hog-b was shed {} ms after hog-a, inside hog-a's tick",
        b.at_epoch_ms - a.at_epoch_ms
    );
}

/// BC7/BC8: unknown pressure sheds nothing, and is said on each change into unknown, with its
/// reason, and once on each return to a known reading. Unknown is neither below nor high: two highs
/// around an unknown never hold, and two unknowns are never a band.
#[test]
fn unknown_pressure_is_said_on_each_change_and_sheds_nothing() {
    use ark_core::shed::PressureUnknown;
    ark_supervisor::driver::keep_said();
    let run = shed_run_family(
        shed_manifest("exec sleep 60", 2_000),
        &SHED_FAMILY,
        &[0, 0, 0, 0],
        Some(100),
        &[None, None, Some(90), None, Some(90), None],
        BTreeMap::new(),
        Rigging {
            unknown_as: PressureUnknown::HiddenLimit,
            ..Rigging::default()
        },
    );
    wait_until("every child running", Duration::from_secs(20), || {
        run.all_running(&SHED_FAMILY).then_some(())
    });
    thread::sleep(Duration::from_millis(15_000));
    assert!(run.all_running(&SHED_FAMILY));
    for name in SHED_FAMILY {
        assert!(witnesses_of(&run.spool, name).is_empty(), "{name}");
    }
    run.stop();
    let said = ark_supervisor::driver::said();
    let unknown = said
        .iter()
        .filter(|line| line.contains("memory pressure is unknown (HiddenLimit)"))
        .count();
    let known = said
        .iter()
        .filter(|line| line.contains("known again") && line.contains("HiddenLimit"))
        .count();
    assert_eq!((unknown, known), (3, 3), "{said:?}");
}

/// BC8: a death that races a shed is judged as a death. The pressure reads high only once hog-a is
/// a zombie (exited, not yet reaped), so the request lands for a pid that has died; hog-a exits
/// non-zero on its own. Its death check runs before it looks for a request, judges the death
/// (a verdict), and drops the request, which is said.
#[test]
fn a_death_racing_a_shed_is_judged_as_a_death_and_its_request_dropped() {
    ark_supervisor::driver::keep_said();
    let run = shed_run_family(
        shed_manifest("sleep 5; exit 3", 2_000),
        &SHED_FAMILY,
        &[0, 0, 0, 0],
        Some(100),
        &[Some(90)],
        BTreeMap::new(),
        Rigging {
            zombie_gate: Some("hog-a"),
            ..Rigging::default()
        },
    );
    // The witness is written before its verdict is decided: wait for the verdict.
    let summary = wait_until(
        "hog-a's death with its verdict",
        Duration::from_secs(20),
        || {
            witnesses_of(&run.spool, "hog-a")
                .into_iter()
                .find(|witness| witness.verdict.is_some())
        },
    );
    let witness = run.spool.read_witness(&summary.cid).unwrap();
    assert!(witness.verdict.is_some());
    assert_eq!(witness.shed, None);
    thread::sleep(Duration::from_millis(1_000));
    let entry = passport_of(&run.spool)
        .and_then(|passport| passport.processes.into_iter().find(|p| p.name == "hog-a"))
        .expect("hog-a's passport entry");
    assert_eq!(entry.shed, None, "no shed record");
    run.stop();
    let said = ark_supervisor::driver::said();
    assert!(
        said.iter()
            .any(|line| line.contains("dropped the shed asked of hog-a")
                && line.contains("died before taking it")),
        "{said:?}"
    );
}

/// BC8: a shed child stays shed while pressure is low for several ticks: it is not restarted and
/// no restart intent is written.
#[test]
fn a_shed_child_stays_shed_while_pressure_is_low() {
    let run = shed_run_scripted(
        shed_manifest("exec sleep 60", 2_000),
        [0, 0, 0, 0],
        Some(100),
        &[Some(90), Some(90)],
    );
    shed_witness(&run, "hog-a");
    thread::sleep(Duration::from_millis(6_500));
    let entry = passport_of(&run.spool)
        .and_then(|passport| passport.processes.into_iter().find(|p| p.name == "hog-a"))
        .expect("hog-a's passport entry");
    assert!(entry.pid.is_none() && entry.shed.is_some());
    assert_eq!(witnesses_of(&run.spool, "hog-a").len(), 1);
    assert!(!intents_of(run.root.path(), "hog-a")
        .iter()
        .any(|intent| matches!(intent.action, IntentAction::Restart { .. })));
    run.stop();
}

/// Each rung needs a fresh pair of ticks after the last death.
#[test]
fn five_rungs_need_five_fresh_pairs_of_ticks() {
    const FAMILY: [&str; 7] = [
        "keeper",
        "hog-a",
        "hog-b",
        "hog-c",
        "hog-d",
        "hog-e",
        "bystander",
    ];
    let sleeper = |name: &str| child(name, "exec sleep 60", Vec::new(), policy(0, 2_000));
    let manifest = RuntimeManifest {
        processes: FAMILY.iter().map(|name| sleeper(name)).collect(),
        envelope: Some(ark_core::manifest::RuntimeEnvelope {
            protected: vec!["keeper".into()],
            shed_order: FAMILY[1..6].iter().map(|name| name.to_string()).collect(),
            ..ark_core::manifest::RuntimeEnvelope::default()
        }),
        ..RuntimeManifest::default()
    };
    // 105 of 100, and still 100 after five sheds: hard throughout.
    let run = shed_run_family(
        manifest,
        &FAMILY,
        &[100, 1, 1, 1, 1, 1, 0],
        Some(100),
        &[],
        BTreeMap::new(),
        Rigging::default(),
    );
    let at: Vec<u64> = FAMILY[1..6]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let record = shed_witness(&run, name).shed.unwrap();
            assert_eq!(record.rung, i as u32);
            assert_eq!(
                record.readings.unwrap().map(|r| r.committed_bytes),
                [105 - i as u64; 2]
            );
            record.at_epoch_ms
        })
        .collect();
    run.stop();
    assert!(at.windows(2).all(|p| p[1] >= p[0] + 3900), "{at:?}");
}

/// BC9: a measure this ark does not implement is read, and nothing is shed on it.
#[test]
fn a_measure_this_ark_does_not_implement_sheds_nothing() {
    ark_supervisor::driver::keep_said();
    let mut manifest = shed_manifest("exec sleep 60", 2_000);
    manifest.envelope.as_mut().unwrap().measure = ark_core::manifest::Measure::Unknown;
    let run = shed_run(manifest, [60, 5, 5, 40], Some(100));
    wait_until("every child running", Duration::from_secs(20), || {
        run.all_running(&SHED_FAMILY).then_some(())
    });
    thread::sleep(Duration::from_millis(6_500));
    assert!(run.all_running(&SHED_FAMILY));
    run.stop();
    let said = ark_supervisor::driver::said();
    assert!(
        said.iter().any(|line| line.contains("memory measure")
            && line.contains("does not implement")
            && line.contains("nothing is shed")),
        "{said:?}"
    );
}

/// A spool whose passport write fails once, the first time a passport matching `trigger` is
/// written: a passport that cannot be written at that moment.
struct FlakySink {
    inner: Spool,
    trigger: fn(&Passport) -> bool,
    failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Further passport writes matching `trigger` to refuse after the first (BD6: a passport
    /// that keeps failing).
    more_passport_refusals: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Stop intents to refuse (BD5), counted down.
    stop_intent_refusals: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Passport writes refused, all told.
    passport_refused: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl WitnessSink for FlakySink {
    fn intent(&mut self, i: &Intent) -> Result<(), ark_core::SinkError> {
        if matches!(i.action, ark_core::intent::IntentAction::Stop { .. })
            && self
                .stop_intent_refusals
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok()
        {
            return Err(ark_core::SinkError::Io(
                "injected: the intent log refused".into(),
            ));
        }
        self.inner.intent(i)
    }
    fn witness(&mut self, w: &ark_core::DeathWitness) -> Result<String, ark_core::SinkError> {
        self.inner.witness(w)
    }
    fn incident(&mut self, i: &Incident) -> Result<(), ark_core::SinkError> {
        self.inner.incident(i)
    }
    fn passport(&mut self, p: &Passport) -> Result<(), ark_core::SinkError> {
        if (self.trigger)(p)
            && (!self.failed.swap(true, Ordering::SeqCst)
                || self
                    .more_passport_refusals
                    .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                    .is_ok())
        {
            self.passport_refused.fetch_add(1, Ordering::SeqCst);
            return Err(ark_core::SinkError::Io("injected: the disk refused".into()));
        }
        self.inner.passport(p)
    }
    fn tally(
        &mut self,
        process: &str,
        t: &ark_core::DeathTally,
    ) -> Result<(), ark_core::SinkError> {
        self.inner.tally(process, t)
    }
    fn load_tally(
        &self,
        process: &str,
    ) -> Result<Option<ark_core::DeathTally>, ark_core::SinkError> {
        self.inner.load_tally(process)
    }
    fn load_passport(&self) -> Result<Option<Passport>, ark_core::SinkError> {
        self.inner.load_passport()
    }
}

fn supervisor_with_flaky_sink(
    manifest: &RuntimeManifest,
    berth: &Berth,
    driver: Box<dyn Driver>,
    trigger: fn(&Passport) -> bool,
) -> (Supervisor, std::sync::Arc<std::sync::atomic::AtomicBool>) {
    let (supervisor, failed, _) =
        supervisor_with_refusing_sink(manifest, berth, driver, trigger, 0, 0);
    (supervisor, failed)
}

/// [`supervisor_with_flaky_sink`], refusing `more_passport` further matching passport writes and
/// the first `stop_intents` stop intents; the third value counts the passport writes refused.
fn supervisor_with_refusing_sink(
    manifest: &RuntimeManifest,
    berth: &Berth,
    driver: Box<dyn Driver>,
    trigger: fn(&Passport) -> bool,
    more_passport: u32,
    stop_intents: u32,
) -> (
    Supervisor,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
    std::sync::Arc<std::sync::atomic::AtomicU32>,
) {
    let scope = Supervisor::scope_for(manifest, berth).unwrap();
    let failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let refused = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let sink = FlakySink {
        inner: Spool::open(&berth.data_root, scope).unwrap(),
        trigger,
        failed: failed.clone(),
        more_passport_refusals: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(
            more_passport,
        )),
        stop_intent_refusals: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(stop_intents)),
        passport_refused: refused.clone(),
    };
    let supervisor = Supervisor::new(
        manifest.clone(),
        berth.clone(),
        driver,
        Box::new(sink),
        Box::new(SystemClock),
    )
    .unwrap();
    (supervisor, failed, refused)
}

/// BD5: a stop intent that cannot be written never holds back a withdrawal's signal. The child
/// is signalled and witnessed as withdrawn, its sibling keeps running, the run is not brought
/// down, the failure is said in one line, and the intent is written at the next state change.
#[test]
fn a_withdrawal_whose_stop_intent_cannot_be_written_still_signals_and_writes_it_late() {
    use ark_core::{
        enforce::NoLeaf, intent::IntentAction, manifest::ProcessQuota, passport::EffectiveTier,
    };

    ark_supervisor::driver::keep_said();
    let root = tempfile::tempdir().unwrap();
    let mut required = child("required", "exec sleep 30", Vec::new(), policy(0, 2_000));
    required.quota = Some(ProcessQuota {
        memory_max_bytes: Some(32 << 20),
        require_tier: Some(EffectiveTier::Enforced),
        ..ProcessQuota::default()
    });
    let sibling = child("sibling", "exec sleep 30", Vec::new(), policy(0, 2_000));
    let manifest = RuntimeManifest {
        schema: 2,
        processes: vec![required, sibling],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().into(), &["required", "sibling"]);
    let (driver, _looks, started) = losing("required", NoLeaf::LeftLeaf);
    let (supervisor, _failed, _refused) =
        supervisor_with_refusing_sink(&manifest, &berth, Box::new(driver), |_| false, 0, 1);
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);
    let summary = wait_until("the withdrawal witness", Duration::from_secs(20), || {
        witnesses_of(&spool, "required").into_iter().next()
    });
    let full = spool.read_witness(&summary.cid).unwrap();
    // Signalled with the policy's stop signal (2), never killed: the signal went out at once.
    assert_eq!(
        full.exit,
        ark_core::exit::ExitClass::Signaled {
            signal: libc::SIGINT,
            core_dumped: false
        }
    );
    let last = full
        .last_intent
        .as_ref()
        .expect("the witness names the decision");
    assert!(
        matches!(last.action, IntentAction::Stop { .. }) && last.reason.starts_with("withdrawn"),
        "{last:?}"
    );
    let entry = full
        .passport
        .processes
        .iter()
        .find(|entry| entry.name == "required")
        .unwrap();
    assert!(entry
        .enforcement
        .as_ref()
        .is_some_and(|enforcement| enforcement.withdrawn.is_some()));
    let pid = started.lock().unwrap().expect("started");
    // SAFETY: signal 0 only checks existence; the supervisor reaped its own child.
    assert_ne!(unsafe { libc::kill(pid as libc::pid_t, 0) }, 0);
    let sibling_pid = passport_of(&spool)
        .unwrap()
        .processes
        .into_iter()
        .find(|entry| entry.name == "sibling")
        .and_then(|entry| entry.pid)
        .expect("the sibling keeps running");
    // SAFETY: signal 0 only checks existence.
    assert_eq!(unsafe { libc::kill(sibling_pid as libc::pid_t, 0) }, 0);
    // Written late, at the death that followed.
    let intents = intents_of(root.path(), "required");
    assert!(
        intents
            .iter()
            .any(|intent| matches!(intent.action, IntentAction::Stop { .. })
                && intent.reason.starts_with("withdrawn")),
        "{intents:?}"
    );
    shutdown.store(true, Ordering::SeqCst);
    let outcome = running
        .join()
        .unwrap()
        .expect("the run is not brought down");
    assert_eq!(outcome.exit_code, 3);
    let said = ark_supervisor::driver::said();
    let lines: Vec<_> = said
        .iter()
        .filter(|line| line.contains("required") && line.contains("intent"))
        .collect();
    assert_eq!(
        lines.len(),
        2,
        "one line for the failure, one when written: {said:?}"
    );
    assert!(lines[0].contains("could not be written") && lines[0].contains("signal is sent"));
    assert!(lines[1].contains("now written"));
}

/// BB7: a passport that cannot be written when a withdrawal is decided never loses the
/// withdrawal. The child is still stopped and witnessed as withdrawn, the run still ends 3, and
/// the error is printed.
#[test]
fn a_withdrawal_survives_a_passport_that_cannot_be_written_at_that_moment() {
    use ark_core::{enforce::NoLeaf, manifest::ProcessQuota, passport::EffectiveTier};

    ark_supervisor::driver::keep_said();
    let root = tempfile::tempdir().unwrap();
    let mut required = child("required", "exec sleep 30", Vec::new(), policy(0, 2_000));
    required.quota = Some(ProcessQuota {
        memory_max_bytes: Some(32 << 20),
        require_tier: Some(EffectiveTier::Enforced),
        ..ProcessQuota::default()
    });
    let manifest = RuntimeManifest {
        schema: 2,
        processes: vec![required],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().into(), &["required"]);
    let (driver, _looks, _started) = losing("required", NoLeaf::LeftLeaf);
    let (supervisor, failed) =
        supervisor_with_flaky_sink(&manifest, &berth, Box::new(driver), |passport| {
            passport.processes.iter().any(|entry| {
                entry
                    .enforcement
                    .as_ref()
                    .is_some_and(|enforcement| enforcement.withdrawn.is_some())
            })
        });
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);
    let summary = wait_until("the withdrawal witness", Duration::from_secs(20), || {
        witnesses_of(&spool, "required").into_iter().next()
    });
    assert!(
        failed.load(Ordering::SeqCst),
        "the passport write was refused"
    );
    let full = spool.read_witness(&summary.cid).unwrap();
    let entry = &full.passport.processes[0];
    assert!(
        entry
            .enforcement
            .as_ref()
            .is_some_and(|enforcement| enforcement.withdrawn.is_some()),
        "the witness carries the withdrawal"
    );
    shutdown.store(true, Ordering::SeqCst);
    let outcome = running.join().unwrap().expect("the run survives the write");
    assert_eq!(outcome.exit_code, 3);
    assert!(
        ark_supervisor::driver::said()
            .iter()
            .any(|line| line.contains("required") && line.contains("passport could not be written")),
        "the error is reported"
    );
}

/// BB7: a passport that cannot be written when a shed is taken never loses the shed.
#[test]
fn a_shed_survives_a_passport_that_cannot_be_written_at_that_moment() {
    ark_supervisor::driver::keep_said();
    let manifest = shed_manifest("exec sleep 60", 2_000);
    let root = tempfile::tempdir().unwrap();
    let berth = berth_for(&manifest, root.path().into(), &SHED_FAMILY);
    let driver = PressureDriver {
        weights: SHED_FAMILY.into_iter().zip([30, 30, 10, 15]).collect(),
        limit: Some(100),
        live: Default::default(),
        script: Default::default(),
        settle_as: Default::default(),
        zombie_gate: Default::default(),
        reaped_after_ask: Default::default(),
        unknown_as: ark_core::shed::PressureUnknown::CommittedUnreadable,
    };
    let (supervisor, failed) =
        supervisor_with_flaky_sink(&manifest, &berth, Box::new(driver), |passport| {
            passport.processes.iter().any(|entry| entry.shed.is_some())
        });
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);
    let summary = wait_until("the shed witness of hog-a", Duration::from_secs(20), || {
        witnesses_of(&spool, "hog-a").into_iter().next()
    });
    assert!(
        failed.load(Ordering::SeqCst),
        "the passport write was refused"
    );
    let witness = spool.read_witness(&summary.cid).unwrap();
    assert!(
        witness.shed.is_some(),
        "the witness carries the shed record"
    );
    shutdown.store(true, Ordering::SeqCst);
    running.join().unwrap().expect("the run survives the write");
    assert!(
        ark_supervisor::driver::said()
            .iter()
            .any(|line| line.contains("hog-a") && line.contains("passport could not be written")),
        "the error is reported"
    );
}

/// BD6: a supervisor over the bounding driver on a fixture cgroup (this test process alone in
/// it, delegated), with the cgroup's directory to find the child's leaf in.
fn bounding_supervisor(
    manifest: &RuntimeManifest,
    berth: &Berth,
) -> (Supervisor, tempfile::TempDir) {
    bounding_supervisor_on(manifest, berth, |fixture| Box::new(fixture))
}

/// [`bounding_supervisor`], reaching the fixture through the filesystem `wrap` makes of it.
fn bounding_supervisor_on(
    manifest: &RuntimeManifest,
    berth: &Berth,
    wrap: impl FnOnce(ark_supervisor::enforce::DirFs) -> Box<dyn ark_supervisor::enforce::CgroupFs>,
) -> (Supervisor, tempfile::TempDir) {
    use ark_core::limits::{CgroupState, CoresSource, Governing, Hard, LimitChain};
    use ark_supervisor::enforce::{BerthLock, BoundingDriver, DirFs, Enclosure};

    let cgroup = tempfile::tempdir().unwrap();
    for (file, text) in [
        ("cgroup.procs", format!("{}\n", std::process::id())),
        (
            "cgroup.controllers",
            "cpuset cpu io memory pids\n".to_string(),
        ),
        ("cgroup.subtree_control", String::new()),
        ("cgroup.type", "domain\n".to_string()),
    ] {
        std::fs::write(cgroup.path().join(file), text).unwrap();
    }
    std::fs::create_dir_all(&berth.data_root).unwrap();
    let enclosure = Enclosure::establish(
        wrap(DirFs::fixture(cgroup.path().to_path_buf())),
        std::process::id(),
        berth,
        BerthLock::take(berth).unwrap().expect("this berth's lock"),
    );
    assert_eq!(enclosure.not_delegated(), None);
    let chain = LimitChain {
        hard: Hard {
            memory_bytes: Some(8 << 30),
            cores: Some(8),
            cores_source: CoresSource::CpuInfo,
            virtual_machine: Some(false),
        },
        boundaries: Vec::new(),
        cgroup: CgroupState::V1Only,
        governing: Governing {
            memory: None,
            cpu_millis: None,
            pids: None,
        },
    };
    let driver = BoundingDriver::with(enclosure, None, chain);
    (
        supervisor_with_driver(manifest, berth, Box::new(driver)),
        cgroup,
    )
}

/// The child's leaf in a fixture cgroup (any directory but the supervisor's own).
fn child_leaf(cgroup: &std::path::Path) -> std::path::PathBuf {
    std::fs::read_dir(cgroup)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .ends_with("supervisor")
        })
        .expect("the child's leaf")
}

fn bounded_manifest(require: bool) -> RuntimeManifest {
    use ark_core::{manifest::ProcessQuota, passport::EffectiveTier};
    let mut bounded = child("bounded", "exec sleep 30", Vec::new(), policy(60, 2_000));
    bounded.quota = Some(ProcessQuota {
        memory_max_bytes: Some(32 << 20),
        require_tier: require.then_some(EffectiveTier::Enforced),
        ..ProcessQuota::default()
    });
    RuntimeManifest {
        schema: 2,
        processes: vec![bounded],
        ..RuntimeManifest::default()
    }
}

/// A fixture cgroup in which somebody raises `memory.max` each time ark has read its own ceiling
/// back. A writer on its own clock can land between ark's write and that read, which is a knob
/// that reads back a different value (`KnobRefused`), not one contested between looks.
struct Raised(ark_supervisor::enforce::DirFs);

impl ark_supervisor::enforce::CgroupFs for Raised {
    fn read(&self, rel: &Path) -> std::io::Result<String> {
        let read = self.0.read(rel)?;
        if rel.ends_with("memory.max") && read.trim() != "max" {
            self.0.write(rel, "max\n")?;
        }
        Ok(read)
    }
    fn write(&self, rel: &Path, value: &str) -> std::io::Result<()> {
        self.0.write(rel, value)
    }
    fn mkdir(&self, rel: &Path) -> std::io::Result<()> {
        self.0.mkdir(rel)
    }
    fn rmdir(&self, rel: &Path) -> std::io::Result<()> {
        self.0.rmdir(rel)
    }
    fn child_dirs(&self, rel: &Path) -> std::io::Result<Vec<String>> {
        self.0.child_dirs(rel)
    }
    fn writable(&self, rel: &Path) -> bool {
        self.0.writable(rel)
    }
    fn open_for_join(&self, rel: &Path) -> std::io::Result<std::os::fd::OwnedFd> {
        self.0.open_for_join(rel)
    }
    fn membership(&self, pid: u32) -> Option<String> {
        self.0.membership(pid)
    }
    fn root(&self) -> Option<PathBuf> {
        self.0.root()
    }
    fn open_at(&self, root: &Path) -> Option<Box<dyn ark_supervisor::enforce::CgroupFs>> {
        self.0.open_at(root)
    }
    fn on_cgroup2(&self, abs: &Path) -> bool {
        self.0.on_cgroup2(abs)
    }
    fn mount(&self) -> Option<PathBuf> {
        self.0.mount()
    }
}

/// BD6 (BB8 through the supervisor): a memory.max raised again before every two-second look is
/// put back five times running; the resource is lowered as contested and the child, which
/// required Enforced, is withdrawn and witnessed with that reason.
#[test]
fn a_contested_knob_on_a_child_that_required_the_tier_ends_in_a_witnessed_withdrawal() {
    use ark_core::enforce::{Applied, CgroupKnob, NoLeaf, NotApplied};

    let root = tempfile::tempdir().unwrap();
    let manifest = bounded_manifest(true);
    let berth = berth_for(&manifest, root.path().join("data"), &["bounded"]);
    let (supervisor, _cgroup) =
        bounding_supervisor_on(&manifest, &berth, |fixture| Box::new(Raised(fixture)));
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);
    wait_until("bounded starts", Duration::from_secs(10), || {
        passport_of(&spool)?
            .processes
            .into_iter()
            .find(|entry| entry.name == "bounded" && entry.pid.is_some())
    });
    let summary = wait_until("the withdrawal witness", Duration::from_secs(25), || {
        witnesses_of(&spool, "bounded").into_iter().next()
    });
    let full = spool.read_witness(&summary.cid).unwrap();
    let contested = NoLeaf::KnobContested {
        knob: CgroupKnob::MemoryMax,
    };
    let enforcement = full.passport.processes[0]
        .enforcement
        .clone()
        .expect("the lowered record");
    assert_eq!(
        enforcement.withdrawn.as_ref().map(|w| w.why.clone()),
        Some(contested.clone()),
        "{enforcement:?}"
    );
    assert_eq!(
        enforcement.resources[0].applied,
        Applied::NotApplied {
            why: NotApplied::Contested
        }
    );
    assert_eq!(enforcement.resources[0].leaf_refused, Some(contested));
    assert!(
        matches!(
            full.last_intent.as_ref().map(|i| &i.action),
            Some(IntentAction::Stop { .. })
        ),
        "{:?}",
        full.last_intent
    );
    shutdown.store(true, Ordering::SeqCst);
    let outcome = running.join().unwrap().unwrap();
    assert_eq!(outcome.exit_code, 3, "a withdrawn child is not delivered");
}

/// BD6 (BB6 at the witness): a quota kill right after ark put the ceiling back is witnessed
/// with the exit class of a quota kill and the put-back as drift, in the DeathWitness itself.
#[test]
fn a_kill_after_a_put_back_is_witnessed_with_its_drift() {
    use ark_core::enforce::{CgroupKnob, Drift};

    ark_supervisor::driver::keep_said();
    let root = tempfile::tempdir().unwrap();
    let manifest = bounded_manifest(false);
    let berth = berth_for(&manifest, root.path().join("data"), &["bounded"]);
    let (supervisor, cgroup) = bounding_supervisor(&manifest, &berth);
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);
    let pid = wait_until("bounded starts", Duration::from_secs(10), || {
        passport_of(&spool)?
            .processes
            .into_iter()
            .find(|entry| entry.name == "bounded")
            .and_then(|entry| entry.pid)
    });
    let leaf = child_leaf(cgroup.path());
    std::fs::write(leaf.join("memory.max"), "max\n").unwrap();
    wait_until("the put-back", Duration::from_secs(10), || {
        ark_supervisor::driver::said()
            .iter()
            .any(|line| line.contains("bounded's memory.max changed in its leaf"))
            .then_some(())
    });
    // The put-back ceiling then kills the child: the kernel's counters, as the fixture holds them.
    for file in ["memory.events", "memory.events.local"] {
        std::fs::write(
            leaf.join(file),
            "low 0\nhigh 3\nmax 9\noom 1\noom_kill 1\noom_group_kill 1\n",
        )
        .unwrap();
    }
    std::fs::write(leaf.join("memory.peak"), (32u64 << 20).to_string()).unwrap();
    std::fs::write(leaf.join("cgroup.procs"), "").unwrap();
    sigkill(pid);
    let summary = wait_until("the kill's witness", Duration::from_secs(10), || {
        witnesses_of(&spool, "bounded").into_iter().next()
    });
    let full = spool.read_witness(&summary.cid).unwrap();
    assert_eq!(
        full.exit,
        ExitClass::OomKilled,
        "a quota kill, in the witness"
    );
    let breach = full.breach.as_ref().expect("the breach is witnessed");
    assert!(
        breach.drift.contains(&Drift::KnobChanged {
            knob: CgroupKnob::MemoryMax
        }),
        "{breach:?}"
    );
    shutdown.store(true, Ordering::SeqCst);
    let _ = running.join().unwrap();
}

/// BD6 (BB7): a passport that fails to write on every state change of a withdrawal still loses
/// nothing: the child is stopped and witnessed as withdrawn, the run ends 3, and the failure is
/// said once per failed write.
#[test]
fn a_withdrawal_survives_a_passport_that_keeps_failing_to_write() {
    use ark_core::{enforce::NoLeaf, manifest::ProcessQuota, passport::EffectiveTier};

    ark_supervisor::driver::keep_said();
    let root = tempfile::tempdir().unwrap();
    let mut refused_often = child(
        "refused-often",
        "exec sleep 30",
        Vec::new(),
        policy(0, 2_000),
    );
    refused_often.quota = Some(ProcessQuota {
        memory_max_bytes: Some(32 << 20),
        require_tier: Some(EffectiveTier::Enforced),
        ..ProcessQuota::default()
    });
    let manifest = RuntimeManifest {
        schema: 2,
        processes: vec![refused_often],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().into(), &["refused-often"]);
    let (driver, _looks, started) = losing("refused-often", NoLeaf::LeftLeaf);
    // Every passport carrying the withdrawal fails to write, up to ten times: the withdrawal,
    // the stop, the death and the settle each try.
    let (supervisor, _failed, refused) = supervisor_with_refusing_sink(
        &manifest,
        &berth,
        Box::new(driver),
        |passport| {
            passport.processes.iter().any(|entry| {
                entry
                    .enforcement
                    .as_ref()
                    .is_some_and(|enforcement| enforcement.withdrawn.is_some())
            })
        },
        9,
        0,
    );
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);
    let summary = wait_until("the withdrawal witness", Duration::from_secs(20), || {
        witnesses_of(&spool, "refused-often").into_iter().next()
    });
    let full = spool.read_witness(&summary.cid).unwrap();
    assert!(
        full.passport.processes[0]
            .enforcement
            .as_ref()
            .is_some_and(|enforcement| enforcement.withdrawn.is_some()),
        "the witness carries the withdrawal"
    );
    assert!(
        matches!(full.exit, ExitClass::Signaled { .. }),
        "{:?}",
        full.exit
    );
    let pid = started.lock().unwrap().expect("started");
    // SAFETY: signal 0 only checks existence; the supervisor reaped its own child.
    assert_ne!(unsafe { libc::kill(pid as libc::pid_t, 0) }, 0, "stopped");
    shutdown.store(true, Ordering::SeqCst);
    let outcome = running
        .join()
        .unwrap()
        .expect("the run survives the writes");
    assert_eq!(outcome.exit_code, 3);
    let failures = refused.load(Ordering::SeqCst) as usize;
    assert!(
        failures >= 2,
        "the passport kept failing across state changes: {failures}"
    );
    let said = ark_supervisor::driver::said()
        .iter()
        .filter(|line| {
            line.contains("refused-often") && line.contains("passport could not be written")
        })
        .count();
    assert_eq!(said, failures, "one line per failed write");
}

/// BB9 (1): the two-second tick, driven by the supervisor through the bounding driver (not
/// `recheck` called directly), lowers the tier the passport carries: the tier is read from the
/// passport after the tick, not taken from the start. The failed re-apply is said.
#[test]
fn the_supervisors_tick_lowers_the_passport_tier_through_the_bounding_driver() {
    use std::os::unix::fs::PermissionsExt;

    use ark_core::{
        enforce::{Applied, CgroupKnob, NoLeaf, NotApplied},
        limits::{CgroupState, CoresSource, Governing, Hard, LimitChain},
        manifest::ProcessQuota,
        passport::EffectiveTier,
    };
    use ark_supervisor::enforce::{BerthLock, BoundingDriver, DirFs, Enclosure};

    // BD6: the put-back is refused by a 0444 knob, which root writes anyway.
    // SAFETY: geteuid takes nothing and cannot fail.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!(
            "skipped: running as root, which writes a 0444 file, so this test cannot make the \
             put-back fail"
        );
        return;
    }
    ark_supervisor::driver::keep_said();
    let root = tempfile::tempdir().unwrap();
    // A fixture cgroup: this test process alone in it, delegated, offering the controllers.
    let cgroup = tempfile::tempdir().unwrap();
    for (file, text) in [
        ("cgroup.procs", format!("{}\n", std::process::id())),
        (
            "cgroup.controllers",
            "cpuset cpu io memory pids\n".to_string(),
        ),
        ("cgroup.subtree_control", String::new()),
        ("cgroup.type", "domain\n".to_string()),
    ] {
        std::fs::write(cgroup.path().join(file), text).unwrap();
    }
    let mut bounded = child("bounded", "exec sleep 30", Vec::new(), policy(0, 2_000));
    bounded.quota = Some(ProcessQuota {
        memory_max_bytes: Some(32 << 20),
        ..ProcessQuota::default()
    });
    let manifest = RuntimeManifest {
        schema: 2,
        processes: vec![bounded],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, root.path().join("data"), &["bounded"]);
    std::fs::create_dir_all(&berth.data_root).unwrap();
    let enclosure = Enclosure::establish(
        Box::new(DirFs::fixture(cgroup.path().to_path_buf())),
        std::process::id(),
        &berth,
        BerthLock::take(&berth).unwrap().expect("this berth's lock"),
    );
    assert_eq!(enclosure.not_delegated(), None);
    let chain = LimitChain {
        hard: Hard {
            memory_bytes: Some(8 << 30),
            cores: Some(8),
            cores_source: CoresSource::CpuInfo,
            virtual_machine: Some(false),
        },
        boundaries: Vec::new(),
        cgroup: CgroupState::V1Only,
        governing: Governing {
            memory: None,
            cpu_millis: None,
            pids: None,
        },
    };
    let driver = BoundingDriver::with(enclosure, None, chain);
    let supervisor = supervisor_with_driver(&manifest, &berth, Box::new(driver));
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let spool = reader(&berth, &manifest);
    let started = wait_until("bounded starts enforced", Duration::from_secs(10), || {
        passport_of(&spool)?
            .processes
            .into_iter()
            .find(|entry| entry.name == "bounded" && entry.pid.is_some())
    });
    assert_eq!(started.effective_tier, EffectiveTier::Enforced);
    // Someone raises the ceiling and takes the knob from ark: it cannot be put back.
    let leaf = std::fs::read_dir(cgroup.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .ends_with("supervisor")
        })
        .expect("the child's leaf");
    let knob = leaf.join("memory.max");
    std::fs::write(&knob, "max\n").unwrap();
    std::fs::set_permissions(&knob, std::fs::Permissions::from_mode(0o444)).unwrap();
    let entry = wait_until(
        "the tick lowers the passport tier",
        Duration::from_secs(10),
        || {
            passport_of(&spool)?.processes.into_iter().find(|entry| {
                entry.name == "bounded" && entry.effective_tier != EffectiveTier::Enforced
            })
        },
    );
    assert_eq!(entry.effective_tier, EffectiveTier::None);
    assert_eq!(entry.pid, started.pid, "lowered, still the same child");
    let memory = &entry.enforcement.expect("the lowered record").resources[0];
    assert_eq!(
        memory.applied,
        Applied::NotApplied {
            why: NotApplied::LostWhileRunning
        }
    );
    assert_eq!(
        memory.leaf_refused,
        Some(NoLeaf::KnobRefused {
            knob: CgroupKnob::MemoryMax
        })
    );
    assert!(
        ark_supervisor::driver::said()
            .iter()
            .any(|line| line.contains("bounded's bound no longer holds (KnobRefused")),
        "the failed re-apply is said"
    );
    std::fs::set_permissions(&knob, std::fs::Permissions::from_mode(0o644)).unwrap();
    shutdown.store(true, Ordering::SeqCst);
    let outcome = running.join().unwrap().unwrap();
    assert_eq!(outcome.exit_code, 0, "nothing required the tier");
}

#[test]
fn carry_watch_survives_three_ref_updates_then_detects_a_stuck_ref() {
    let data = tempfile::tempdir().unwrap();
    let script = format!(
        r#"
        set -eu
        cd '{}'
        export GIT_AUTHOR_NAME=fixture GIT_COMMITTER_NAME=fixture
        export GIT_AUTHOR_EMAIL=test@example.org GIT_COMMITTER_EMAIL=test@example.org
        git init -q
        tree=$(git mktree </dev/null)
        for generation in one two three; do
            if ! test -f "$generation"; then
                git update-ref refs/heads/disposable "$(git commit-tree "$tree" -m "$generation")"
                touch "$generation"
                break
            fi
        done
        echo launcher >&2
        echo "held-tool-watch carry-watch: refresh-generation root $(git rev-parse refs/heads/disposable)"
        exit 4
    "#,
        data.path().display()
    );
    let manifest = RuntimeManifest {
        processes: vec![child("carry-watch", &script, Vec::new(), policy(0, 1000))],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data.path().into(), &["carry-watch"]);
    let spool = reader(&berth, &manifest);
    let supervisor = supervisor_for(&manifest, &berth);
    let shutdown = supervisor.shutdown_flag();
    let running = thread::spawn(move || supervisor.run());
    let rows = wait_until(
        "three generations and a stuck ref",
        Duration::from_secs(15),
        || {
            let rows = decided(&spool, "carry-watch");
            (rows.len() >= 5 || running.is_finished()).then_some(rows)
        },
    );
    shutdown.store(true, Ordering::SeqCst);
    let _outcome = running.join().unwrap();
    for row in &rows {
        let witness = spool.read_witness(&row.cid).unwrap();
        println!(
            "refresh witness {:?} {:?} {:?}",
            row.cid, witness.last_stdout, row.verdict
        );
        assert_eq!(row.exit, ExitClass::Exited { code: 4 });
    }
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(row.verdict, Some(RestartVerdict::Restart { .. })))
            .count(),
        4
    );
}
