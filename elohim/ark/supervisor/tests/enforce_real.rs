//! The bounding driver against the kernel's own cgroups (Linux).
//!
//! Two legs, each of which runs only where it can be measured honestly:
//!
//! - **Enforced.** Needs a cgroup delegated to this test process alone, which the supported way
//!   gives: `systemd-run --user --scope -p Delegate=yes -- <this test binary>`. The test makes one
//!   uniquely named scratch cgroup under its own, moves only itself into it, works only inside it
//!   and removes it on every exit path. Anywhere else it prints
//!   `unmeasured: no delegated cgroup` and passes without touching anything.
//! - **Bounded.** Needs the opposite: a cgroup shared with processes this test did not start (a
//!   terminal's scope), where ark must leave the cgroup alone and fall back to rlimit and nice.
//!   In a dedicated scope it prints `unmeasured: …` and passes.
//!
//! Figures are small on purpose: a 32 MiB ceiling, a child that asks for 48 MiB in one read,
//! swap closed for the leaf so the kill is prompt, and four processes for the pids ceiling. The
//! outer-limit leg sizes its outer ceiling at what this test process already uses plus 48 MiB,
//! and its child asks for 96 MiB under a 256 MiB leaf ceiling: the outer limit, not the leaf's,
//! is the one that fires.
#![cfg(target_os = "linux")]

use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use ark_core::{
    berth::Berth,
    enforce::{BoundResource, CgroupKnob, Drift, NoLeaf},
    manifest::{
        ArtifactRef, ChildPolicy, ChildSpec, ProcessKind, ProcessQuota, Restart, RuntimeManifest,
    },
    EffectiveTier, ExitClass, Passport, RuntimeScope, WitnessSink,
};
use ark_supervisor::{
    driver::Driver,
    enforce::{BerthLock, BoundingDriver, DirFs, Enclosure},
    native::sha256_file,
    reaper::reap_with_rusage,
    spool::Spool,
    supervisor::{Supervisor, SystemClock},
};

const SHELL: &str = "/bin/sh";
const MIB: u64 = 1024 * 1024;
const CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// The two legs move this process between cgroups; never both at once.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn own_cgroup() -> Option<PathBuf> {
    cgroup_of("self")
}

fn cgroup_of(pid: &str) -> Option<PathBuf> {
    let text = fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = text.lines().find_map(|line| line.strip_prefix("0::"))?;
    let path = path.trim_start_matches('/');
    (!path.is_empty()).then(|| Path::new(CGROUP_ROOT).join(path))
}

fn procs_of(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join("cgroup.procs"))
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// The state letter of `pid` (`Z` for a zombie), or `None` when it is gone.
fn state_of(pid: &str) -> Option<char> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit(") ").next()?.chars().next()
}

/// Whether `pid` lives in another cgroup than `own`. A zombie does not: cgroup v2 no longer lists
/// it in `cgroup.procs`, though its `/proc` entry stays until it is reaped.
fn moved_out(pid: &str, own: &Path) -> bool {
    state_of(pid).is_some_and(|state| !matches!(state, 'Z' | 'X'))
        && cgroup_of(pid).is_some_and(|cgroup| cgroup != own)
}

/// This process's own cgroup, when it holds this process alone and this process may write it.
fn delegated_to_us() -> Option<PathBuf> {
    let own = own_cgroup()?;
    let me = std::process::id().to_string();
    if procs_of(&own) != vec![me] {
        return None;
    }
    let writable = |path: &Path| {
        let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: `c` is a valid NUL-terminated path for the duration of the call.
        unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
    };
    (writable(&own)
        && writable(&own.join("cgroup.procs"))
        && writable(&own.join("cgroup.subtree_control")))
    .then_some(own)
}

/// The scratch cgroup and what was changed to make it; undone on drop, on every exit path.
struct Scratch {
    own: PathBuf,
    dir: PathBuf,
    enabled_on_own: Vec<String>,
}

impl Scratch {
    fn make(own: PathBuf) -> Self {
        let dir = own.join(format!(
            "ark-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).expect("make the scratch cgroup");
        let mut scratch = Self {
            own,
            dir,
            enabled_on_own: Vec::new(),
        };
        // Only this process leaves `<own>`, so `<own>` may enable controllers for the scratch.
        fs::write(
            scratch.dir.join("cgroup.procs"),
            std::process::id().to_string(),
        )
        .expect("move this test process into its scratch cgroup");
        let already = fs::read_to_string(scratch.own.join("cgroup.subtree_control")).unwrap();
        for controller in ["memory", "pids", "cpu"] {
            if !already.split_whitespace().any(|c| c == controller)
                && fs::write(
                    scratch.own.join("cgroup.subtree_control"),
                    format!("+{controller}"),
                )
                .is_ok()
            {
                scratch.enabled_on_own.push(controller.to_string());
            }
        }
        scratch
    }
}

impl Drop for Scratch {
    /// The no-internal-process rule fixes the order: a cgroup may take this process back only
    /// once it enables no controller for children, and a controller may be disabled only once
    /// no child enables it.
    fn drop(&mut self) {
        let me = std::process::id().to_string();
        for controller in ["memory", "pids", "cpu"] {
            let _ = fs::write(
                self.dir.join("cgroup.subtree_control"),
                format!("-{controller}"),
            );
        }
        let _ = fs::write(self.dir.join("cgroup.procs"), &me);
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    if let Err(error) = fs::remove_dir(entry.path()) {
                        eprintln!("leaf {:?} not removed: {error}", entry.file_name());
                    }
                }
            }
        }
        for controller in &self.enabled_on_own {
            let _ = fs::write(
                self.own.join("cgroup.subtree_control"),
                format!("-{controller}"),
            );
        }
        if let Err(error) = fs::write(self.own.join("cgroup.procs"), &me) {
            eprintln!("could not move this test process back: {error}");
        }
        if let Err(error) = fs::remove_dir(&self.dir) {
            eprintln!("scratch cgroup not removed: {error}");
        }
    }
}

fn spec(name: &str, script: &str, quota: ProcessQuota) -> ChildSpec {
    ChildSpec {
        name: name.to_string(),
        kind: ProcessKind::Native,
        artifact: ArtifactRef::Pinned {
            cid: None,
            sha256: sha256_file(Path::new(SHELL)).unwrap(),
            bytes: None,
        },
        argv: vec!["{artifact}".into(), "-c".into(), script.to_string()],
        policy: ChildPolicy {
            restart: Restart::Temporary,
            ..ChildPolicy::default()
        },
        quota: Some(quota),
        ..ChildSpec::default()
    }
}

fn memory(bytes: u64) -> ProcessQuota {
    ProcessQuota {
        memory_max_bytes: Some(bytes),
        ..ProcessQuota::default()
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

/// Run the manifest's children under `driver` until every one has died once; return the spool.
fn supervise(manifest: &RuntimeManifest, berth: &Berth, driver: Box<dyn Driver>) -> Spool {
    let scope = Supervisor::scope_for(manifest, berth).unwrap();
    let spool = Spool::open(&berth.data_root, scope).unwrap();
    let supervisor = Supervisor::new(
        manifest.clone(),
        berth.clone(),
        driver,
        Box::new(spool),
        Box::new(SystemClock),
    )
    .unwrap();
    let running = thread::spawn(move || supervisor.run());
    let deadline = Instant::now() + Duration::from_secs(30);
    while !running.is_finished() {
        assert!(Instant::now() < deadline, "supervision did not end");
        thread::sleep(Duration::from_millis(50));
    }
    running.join().unwrap().unwrap();
    Spool::open(&berth.data_root, RuntimeScope::from_berth(berth).unwrap()).unwrap()
}

fn passport(spool: &Spool) -> Passport {
    WitnessSink::load_passport(spool).unwrap().unwrap()
}

fn witness_of(spool: &Spool, process: &str) -> ark_core::DeathWitness {
    let summary = spool
        .list_witnesses()
        .unwrap()
        .into_iter()
        .find(|summary| summary.process == process)
        .unwrap_or_else(|| panic!("no witness for {process}"));
    spool.read_witness(&summary.cid).unwrap()
}

/// A real shed reaches a fork that created a new session. The enclosing test
/// process must own its entire delegated scope.
#[test]
fn a_shed_empties_the_leaf_even_when_a_helper_left_the_group() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let Some(own) = delegated_to_us() else {
        println!("unmeasured: no delegated cgroup");
        return;
    };
    let scratch = Scratch::make(own);
    println!("shed fixture under {}", scratch.dir.display());
    fs::write(scratch.dir.join("memory.max"), (128 * MIB).to_string()).unwrap();
    let data = tempfile::tempdir().unwrap();
    let marker = data.path().join("helper");
    let script=format!("setsid python3 -c 'import time; a=bytearray(8*1024*1024); time.sleep(20)' & echo $! > '{}'; wait",marker.display());
    let manifest = RuntimeManifest {
        processes: vec![spec("forker", &script, memory(32 * MIB))],
        envelope: Some(ark_core::manifest::RuntimeEnvelope {
            graded: Some(ark_core::manifest::Bands {
                soft_pct: 1,
                high_pct: 2,
                hard_pct: 3,
            }),
            shed_order: vec!["forker".into()],
            ..Default::default()
        }),
        ..Default::default()
    };
    let berth = berth_for(&manifest, data.path().into());
    let enclosure = Enclosure::establish(
        Box::new(DirFs::at(scratch.dir.clone())),
        std::process::id(),
        &berth,
        BerthLock::take(&berth).unwrap().unwrap(),
    );
    assert_eq!(enclosure.not_delegated(), None);
    let driver = BoundingDriver::with(enclosure, None, elohim_device_runtime::limits::sense());
    let spool = supervise(&manifest, &berth, Box::new(driver));
    let record = witness_of(&spool, "forker").shed.unwrap();
    assert_eq!(record.leaf, Some(ark_core::shed::ShedLeaf::Emptied));
    assert!(gone_within(wait_for_pid(&marker), Duration::from_secs(2)));
    assert!(!fs::read_dir(&scratch.dir)
        .unwrap()
        .flatten()
        .any(|entry| entry.file_name().to_string_lossy().contains("-forker-")));
}

#[test]
fn enforced_in_a_delegated_cgroup() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let Some(own) = delegated_to_us() else {
        println!("unmeasured: no delegated cgroup");
        return;
    };
    let scratch = Scratch::make(own);
    let data = tempfile::tempdir().unwrap();
    let chain = elohim_device_runtime::limits::sense();

    // 1. Join before exec: the shell reads its own cgroup with a builtin, so the line is what
    //    the program itself sees from its first instruction.
    {
        let manifest = RuntimeManifest {
            processes: vec![spec(
                "joiner",
                "while read line; do case \"$line\" in 0::*) echo \"$line\";; esac; done < /proc/self/cgroup",
                memory(32 * MIB),
            )],
            ..RuntimeManifest::default()
        };
        let mut berth = berth_for(&manifest, data.path().join("join"));
        berth
            .artifacts
            .insert("forker".to_string(), PathBuf::from(SHELL));
        fs::create_dir_all(&berth.data_root).unwrap();
        let enclosure = Enclosure::establish(
            Box::new(DirFs::at(scratch.dir.clone())),
            std::process::id(),
            &berth,
            BerthLock::take(&berth).unwrap().expect("this berth's lock"),
        );
        assert_eq!(enclosure.not_delegated(), None, "scratch establishes");
        let driver = BoundingDriver::with(enclosure, None, chain.clone());
        let mut started = driver.start(&manifest.processes[0], &berth).unwrap();
        let enforcement = started.enforcement.clone().unwrap();
        assert_eq!(enforcement.tier, EffectiveTier::Enforced, "{enforcement:?}");
        let mut seen = String::new();
        started.stdout.read_to_string(&mut seen).unwrap();
        let (class, _) = reap_with_rusage(started.pid).unwrap();
        let leaf = seen.trim().trim_start_matches("0::").to_string();
        let scratch_rel = scratch
            .dir
            .strip_prefix(CGROUP_ROOT)
            .unwrap()
            .display()
            .to_string();
        println!("joiner ran in {leaf}");
        assert!(
            leaf.starts_with(&format!("/{scratch_rel}/ark-")) && leaf.ends_with("-joiner-0"),
            "the program's first read of its cgroup is the child's own leaf: {leaf}"
        );
        let settled = driver.settle(started.pid, class);
        assert_eq!(settled.class, ExitClass::Exited { code: 0 });
        assert!(
            !Path::new(CGROUP_ROOT)
                .join(leaf.trim_start_matches('/'))
                .exists(),
            "the leaf is removed after its child"
        );

        // 2. pids.max with a handful of processes: four allowed, six asked for.
        let pids = spec(
            "forker",
            "for i in 1 2 3 4 5 6; do sleep 1 & done; wait",
            ProcessQuota {
                pids_max: Some(4),
                ..ProcessQuota::default()
            },
        );
        let started = driver.start(&pids, &berth).unwrap();
        assert_eq!(
            started.enforcement.as_ref().unwrap().tier,
            EffectiveTier::Enforced
        );
        let (class, _) = reap_with_rusage(started.pid).unwrap();
        let settled = driver.settle(started.pid, class);
        let breach = settled.breach.expect("the leaf counted refused forks");
        println!("forker: {:?} {breach:?}", settled.class);
        assert!(breach.pids_max_hits >= 1);
        assert_eq!(breach.killed, None, "a refused fork is not a kill");

        // 3. Stop and kill take the whole tree. A stop's first signal goes to the process group,
        //    so a grandchild in the group dies with it; a kill writes the leaf's cgroup.kill, so a
        //    grandchild that left the group (setsid) dies too; and what a child leaves running in
        //    its leaf after it exits is killed with the leaf and counted.
        let marker = data.path().join("grandchild.pid");
        let tree = |name: &str, script: &str| {
            spec(
                name,
                &script.replace("MARKER", &marker.display().to_string()),
                ProcessQuota {
                    pids_max: Some(8),
                    ..ProcessQuota::default()
                },
            )
        };
        for name in ["stopped", "killed", "leaver"] {
            berth
                .artifacts
                .insert(name.to_string(), PathBuf::from(SHELL));
        }
        let stopped = tree("stopped", "sleep 30 & echo $! > MARKER; wait");
        let started = driver.start(&stopped, &berth).unwrap();
        let grandchild = wait_for_pid(&marker);
        driver.signal(started.pid, libc::SIGTERM).unwrap();
        let (class, _) = reap_with_rusage(started.pid).unwrap();
        let gone = gone_within(grandchild, Duration::from_secs(10));
        println!("stop: child {class:?}; grandchild {grandchild} gone: {gone}");
        assert!(gone, "a stop leaves no grandchild of the group");
        driver.settle(started.pid, class);

        fs::remove_file(&marker).unwrap();
        let killed = tree("killed", "setsid sleep 30 & echo $! > MARKER; wait");
        let started = driver.start(&killed, &berth).unwrap();
        let grandchild = wait_for_pid(&marker);
        driver.signal(started.pid, libc::SIGKILL).unwrap();
        let (class, _) = reap_with_rusage(started.pid).unwrap();
        let gone = gone_within(grandchild, Duration::from_secs(10));
        println!("kill: child {class:?}; grandchild {grandchild} (own session) gone: {gone}");
        assert!(
            gone,
            "cgroup.kill takes a grandchild that left the process group"
        );
        let settled = driver.settle(started.pid, class);
        assert!(
            settled
                .breach
                .as_ref()
                .and_then(|b| b.killed.clone())
                .is_none(),
            "ark's own kill is never a quota kill"
        );

        fs::remove_file(&marker).unwrap();
        let leaver = tree("leaver", "setsid sleep 30 & echo $! > MARKER");
        let started = driver.start(&leaver, &berth).unwrap();
        let grandchild = wait_for_pid(&marker);
        let (class, _) = reap_with_rusage(started.pid).unwrap();
        let settled = driver.settle(started.pid, class);
        let gone = gone_within(grandchild, Duration::from_secs(10));
        println!(
            "leaver: {:?}; remained={:?}; grandchild {grandchild} gone: {gone}",
            settled.class,
            settled.breach.as_ref().map(|b| b.remained)
        );
        assert_eq!(settled.class, ExitClass::Exited { code: 0 });
        assert!(settled.breach.expect("the leftover is witnessed").remained >= 1);
        assert!(gone, "the leftover is killed with the leaf");

        // 4. The bound is cooperative: a child running as ark's own uid can raise its own knob and
        //    walk out of its leaf. Both are named at settle, from the knob re-read and from the
        //    membership ark saw when it signalled the child. (It moves into this berth's
        //    supervisor leaf, inside the scratch cgroup this test made.)
        fs::remove_file(&marker).unwrap();
        berth
            .artifacts
            .insert("drifter".to_string(), PathBuf::from(SHELL));
        let drifter = tree(
            "drifter",
            "d=/sys/fs/cgroup$(sed -n 's/^0:://p' /proc/self/cgroup); \
             echo max > \"$d/pids.max\"; \
             s=\"$(dirname \"$d\")/$(basename \"$d\" | cut -d- -f1,2)-supervisor\"; \
             echo $$ > \"$s/cgroup.procs\"; echo $$ > MARKER; exec sleep 30",
        );
        let started = driver.start(&drifter, &berth).unwrap();
        let moved = wait_for_pid(&marker);
        assert_eq!(moved as u32, started.pid);
        driver.signal(started.pid, libc::SIGTERM).unwrap();
        let (class, _) = reap_with_rusage(started.pid).unwrap();
        let settled = driver.settle(started.pid, class);
        let drift = settled.breach.expect("drift is witnessed").drift;
        println!("drifter: {:?}; drift={drift:?}", settled.class);
        assert_eq!(
            drift,
            vec![
                Drift::KnobChanged {
                    knob: CgroupKnob::PidsMax
                },
                Drift::LeftLeaf
            ]
        );

        // 5. A child that walked out of its leaf is still killed by ark's kill: cgroup.kill on
        //    the (now empty) leaf does not reach it, so the pid is sent SIGKILL as well.
        fs::remove_file(&marker).unwrap();
        berth
            .artifacts
            .insert("escaper".to_string(), PathBuf::from(SHELL));
        let escaper = tree(
            "escaper",
            "d=/sys/fs/cgroup$(sed -n 's/^0:://p' /proc/self/cgroup); \
             s=\"$(dirname \"$d\")/$(basename \"$d\" | cut -d- -f1,2)-supervisor\"; \
             echo $$ > \"$s/cgroup.procs\"; echo $$ > MARKER; exec sleep 30",
        );
        let started = driver.start(&escaper, &berth).unwrap();
        assert_eq!(wait_for_pid(&marker) as u32, started.pid);
        driver.signal(started.pid, libc::SIGKILL).unwrap();
        let dead = gone_within(started.pid as i32, Duration::from_secs(10));
        if !dead {
            // SAFETY: plain integers; this test's own child. Never leave it running.
            unsafe { libc::kill(started.pid as libc::pid_t, libc::SIGKILL) };
        }
        let (class, _) = reap_with_rusage(started.pid).unwrap();
        let settled = driver.settle(started.pid, class);
        println!(
            "escaper: left its leaf, then ark's kill: dead within 10 s: {dead}; {:?}; drift={:?}",
            settled.class,
            settled.breach.as_ref().map(|b| b.drift.clone())
        );
        assert!(dead, "a child outside its leaf survived ark's kill");
        assert_eq!(
            settled.class,
            ExitClass::Signaled {
                signal: 9,
                core_dumped: false
            }
        );

        // 6. What is left in a leaf is judged over its whole subtree: a child (a nested ark does
        //    this) makes a cgroup inside its own leaf, moves a grandchild there and exits 0. The
        //    grandchild is killed with the leaf, counted, and the leaf and its sub-cgroup go.
        fs::remove_file(&marker).unwrap();
        berth
            .artifacts
            .insert("nester".to_string(), PathBuf::from(SHELL));
        let nester = tree(
            "nester",
            "d=/sys/fs/cgroup$(sed -n 's/^0:://p' /proc/self/cgroup); \
             mkdir \"$d/sub\" || exit 3; \
             setsid sleep 30 & g=$!; \
             echo $g > \"$d/sub/cgroup.procs\" || exit 4; \
             echo $g > MARKER",
        );
        let started = driver.start(&nester, &berth).unwrap();
        let grandchild = wait_for_pid(&marker);
        let (class, _) = reap_with_rusage(started.pid).unwrap();
        let settled = driver.settle(started.pid, class);
        let gone = gone_within(grandchild, Duration::from_secs(10));
        let nester_leaves: Vec<String> = fs::read_dir(&scratch.dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("-nester-"))
            .collect();
        println!(
            "nester: {:?}; remained={:?}; grandchild {grandchild} in a sub-cgroup gone: {gone}; leaves left: {nester_leaves:?}",
            settled.class,
            settled.breach.as_ref().map(|b| b.remained)
        );
        assert_eq!(settled.class, ExitClass::Exited { code: 0 });
        assert_eq!(
            settled.breach.expect("the leftover is witnessed").remained,
            1,
            "the grandchild in the sub-cgroup is counted"
        );
        assert!(
            gone,
            "the grandchild in the sub-cgroup is killed with the leaf"
        );
        assert!(
            nester_leaves.is_empty(),
            "the leaf and its sub-cgroup are removed"
        );
    }

    // 3. Through the supervisor: one child within its bound, one over it.
    let manifest = RuntimeManifest {
        processes: vec![
            spec(
                "within",
                "dd if=/dev/zero of=/dev/null bs=1M count=1 2>/dev/null",
                memory(32 * MIB),
            ),
            spec(
                "over",
                "dd if=/dev/zero of=/dev/null bs=48M count=1 2>/dev/null",
                memory(32 * MIB),
            ),
        ],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data.path().join("supervised"));
    fs::create_dir_all(&berth.data_root).unwrap();
    let enclosure = Enclosure::establish(
        Box::new(DirFs::at(scratch.dir.clone())),
        std::process::id(),
        &berth,
        BerthLock::take(&berth).unwrap().expect("this berth's lock"),
    );
    assert_eq!(enclosure.not_delegated(), None);
    let driver = BoundingDriver::with(enclosure, None, chain);
    let spool = supervise(&manifest, &berth, Box::new(driver));

    let within = witness_of(&spool, "within");
    println!("within: {:?} breach={:?}", within.exit, within.breach);
    assert_eq!(within.exit, ExitClass::Exited { code: 0 });
    assert_eq!(within.breach, None);

    let over = witness_of(&spool, "over");
    println!("over: {:?} breach={:?}", over.exit, over.breach);
    let peak = over.breach.as_ref().and_then(|b| b.memory_peak);
    println!("over: memory.peak {peak:?} against memory.max {}", 32 * MIB);
    assert!(
        peak.is_some_and(|peak| peak + 4096 >= 32 * MIB),
        "the peak is the evidence the leaf reached its bound: {peak:?}"
    );
    assert_eq!(over.exit, ExitClass::OomKilled);
    let killed = over
        .breach
        .as_ref()
        .and_then(|b| b.killed.clone())
        .expect("a quota kill");
    assert_eq!(killed.resource, BoundResource::Memory);
    assert_eq!(killed.limit, 32 * MIB);
    assert_eq!(killed.tier, EffectiveTier::Enforced);

    let passport = passport(&spool);
    for entry in &passport.processes {
        assert_eq!(
            entry.effective_tier,
            EffectiveTier::Enforced,
            "{}",
            entry.name
        );
        assert!(entry.enforcement.as_ref().unwrap().leaf);
    }
    // No cgroup path reaches a record.
    let scratch_name = scratch
        .dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let records = serde_json::to_string(&(&passport, &within, &over)).unwrap();
    assert!(!records.contains(&scratch_name) && !records.contains(CGROUP_ROOT));
    // Every leaf ark made is gone; only the scratch remains, empty of children.
    let left: Vec<_> = fs::read_dir(&scratch.dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name())
        .collect();
    assert!(left.is_empty(), "leaves left behind: {left:?}");

    // 5. An outer limit kills the child: counted on the witness, never called a quota kill.
    outer_limit_kill(&scratch, data.path());
    drop(scratch);
}

/// The outer level of the outer-limit leg; undone on drop, on every exit path.
struct Outer {
    scratch: PathBuf,
    dir: PathBuf,
}

impl Drop for Outer {
    fn drop(&mut self) {
        let me = std::process::id().to_string();
        let _ = fs::write(self.dir.join("memory.max"), "max");
        let _ = fs::write(
            self.scratch.join("cgroup.subtree_control"),
            "-memory -pids -cpu",
        );
        if let Err(error) = fs::write(self.scratch.join("cgroup.procs"), &me) {
            eprintln!("could not move this test process back into the scratch: {error}");
        }
        if let Err(error) = fs::remove_dir(&self.dir) {
            eprintln!("outer cgroup not removed: {error}");
        }
    }
}

fn outer_limit_kill(scratch: &Scratch, data: &Path) {
    let outer = Outer {
        scratch: scratch.dir.clone(),
        dir: scratch.dir.join("outer"),
    };
    fs::create_dir(&outer.dir).expect("make the outer cgroup");
    // Only this process leaves the scratch, so the scratch may enable controllers for `outer`.
    fs::write(
        outer.dir.join("cgroup.procs"),
        std::process::id().to_string(),
    )
    .expect("move this test process into the outer cgroup");
    fs::write(scratch.dir.join("cgroup.subtree_control"), "+memory +pids")
        .expect("enable memory for the outer cgroup");
    let current: u64 = fs::read_to_string(outer.dir.join("memory.current"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let ceiling = (current / MIB + 48) * MIB;
    fs::write(outer.dir.join("memory.max"), ceiling.to_string()).unwrap();
    let _ = fs::write(outer.dir.join("memory.swap.max"), "0");
    println!(
        "outer: this process uses {} MiB; outer ceiling {} MiB",
        current / MIB,
        ceiling / MIB
    );

    let manifest = RuntimeManifest {
        processes: vec![spec(
            "outerkilled",
            "dd if=/dev/zero of=/dev/null bs=96M count=1 2>/dev/null",
            memory(256 * MIB),
        )],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data.join("outer"));
    fs::create_dir_all(&berth.data_root).unwrap();
    let enclosure = Enclosure::establish(
        Box::new(DirFs::at(outer.dir.clone())),
        std::process::id(),
        &berth,
        BerthLock::take(&berth).unwrap().expect("this berth's lock"),
    );
    assert_eq!(
        enclosure.not_delegated(),
        None,
        "the outer level establishes"
    );
    let chain = elohim_device_runtime::limits::sense();
    let driver = BoundingDriver::with(enclosure, None, chain);
    let started = driver.start(&manifest.processes[0], &berth).unwrap();
    assert_eq!(
        started.enforcement.as_ref().unwrap().tier,
        EffectiveTier::Enforced
    );
    let (class, _) = reap_with_rusage(started.pid).unwrap();
    let settled = driver.settle(started.pid, class);
    println!(
        "outerkilled: {:?} breach={:?}",
        settled.class, settled.breach
    );
    assert!(
        matches!(class, ExitClass::Signaled { signal: 9, .. }),
        "the outer limit killed the child: {class:?}"
    );
    assert_ne!(
        settled.class,
        ExitClass::OomKilled,
        "not this leaf's quota kill"
    );
    let breach = settled.breach.expect("the leaf counted the kill");
    assert_eq!(breach.killed, None);
    assert!(breach.oom_kills >= 1);
    assert_eq!(
        breach.oom_cause,
        Some(ark_core::enforce::OomCause::NotLeafBound)
    );
    drop(driver);
    drop(outer);
}

fn wait_for_pid(marker: &Path) -> i32 {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(pid) = fs::read_to_string(marker)
            .ok()
            .and_then(|text| text.trim().parse().ok())
        {
            return pid;
        }
        assert!(
            Instant::now() < deadline,
            "the child never wrote its grandchild's pid"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Whether `pid` is gone (or a zombie awaiting its new parent) within `patience`.
fn gone_within(pid: i32, patience: Duration) -> bool {
    let deadline = Instant::now() + patience;
    loop {
        // SAFETY: signal 0 only checks existence.
        if unsafe { libc::kill(pid, 0) } != 0 {
            return true;
        }
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        if stat
            .rsplit(") ")
            .next()
            .is_some_and(|rest| rest.starts_with('Z'))
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn bounded_where_the_cgroup_is_shared() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let Some(own) = own_cgroup() else {
        println!("unmeasured: no cgroup v2 membership");
        return;
    };
    if procs_of(&own).len() <= 1 {
        println!("unmeasured: this cgroup holds only this process; the fallback leg runs in a shared one");
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let manifest = RuntimeManifest {
        processes: vec![
            spec(
                "within",
                "dd if=/dev/zero of=/dev/null bs=1M count=1 2>/dev/null",
                memory(32 * MIB),
            ),
            spec(
                "over",
                "dd if=/dev/zero of=/dev/null bs=48M count=1 2>/dev/null",
                memory(32 * MIB),
            ),
        ],
        ..RuntimeManifest::default()
    };
    let berth = berth_for(&manifest, data.path().to_path_buf());
    // A sibling that ends while the test runs and is not reaped: it left the list, not the cgroup.
    let mut zombie = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let zombie_pid = zombie.id().to_string();
    let before = procs_of(&own);
    drop(zombie.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(10);
    while state_of(&zombie_pid) != Some('Z') {
        assert!(Instant::now() < deadline, "the sibling never ended");
        thread::sleep(Duration::from_millis(10));
    }
    let driver = BoundingDriver::sense(&berth, None, BerthLock::take(&berth).unwrap());
    let Some(NoLeaf::Shared) = driver.not_delegated() else {
        panic!(
            "a shared cgroup must be left alone: {:?}",
            driver.not_delegated()
        );
    };
    let spool = supervise(&manifest, &berth, Box::new(driver));

    let within = witness_of(&spool, "within");
    println!("within: {:?}", within.exit);
    assert_eq!(within.exit, ExitClass::Exited { code: 0 });
    let over = witness_of(&spool, "over");
    println!("over: {:?} breach={:?}", over.exit, over.breach);
    assert!(
        matches!(over.exit, ExitClass::Exited { code } if code != 0),
        "the data rlimit refuses the allocation; no counter exists to call it a quota kill"
    );
    assert_eq!(over.breach, None);
    for entry in passport(&spool).processes {
        assert_eq!(
            entry.effective_tier,
            EffectiveTier::Bounded,
            "{}",
            entry.name
        );
        let enforcement = entry.enforcement.unwrap();
        println!("{}: {}", entry.name, enforcement.summary());
        assert!(matches!(enforcement.no_leaf, Some(NoLeaf::Shared)));
    }
    // Nothing moved, nothing made. Siblings in a shared cgroup come and go on their own, so a
    // count proves nothing: every process that was here and is still alive is still here.
    let now = procs_of(&own);
    assert!(before.contains(&zombie_pid) && !now.contains(&zombie_pid));
    for pid in &before {
        assert!(
            now.contains(pid) || !moved_out(pid, &own),
            "process {pid} of the shared cgroup was moved out of it"
        );
    }
    let _ = zombie.wait();
    // The same question finds a live process that is somewhere else.
    assert!(moved_out(
        &std::process::id().to_string(),
        &own.join("elsewhere")
    ));
    assert!(fs::read_dir(&own)
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with("ark-")));
}
