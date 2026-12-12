//! The bounding driver against the kernel's own cgroups (feature `enforce`).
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
//! swap closed for the leaf so the kill is prompt, and four processes for the pids ceiling.
#![cfg(feature = "enforce")]

use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use ark_core::{
    berth::Berth,
    enforce::{BoundResource, NoLeaf},
    manifest::{
        ArtifactRef, ChildPolicy, ChildSpec, ProcessKind, ProcessQuota, Restart, RuntimeManifest,
    },
    EffectiveTier, ExitClass, Passport, RuntimeScope, WitnessSink,
};
use ark_supervisor::{
    driver::Driver,
    enforce::{BoundingDriver, DirFs, Enclosure},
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
    let text = fs::read_to_string("/proc/self/cgroup").ok()?;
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
    drop(scratch);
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
    let before = procs_of(&own).len();
    let driver = BoundingDriver::sense(&berth, None);
    let Some(NoLeaf::Shared { .. }) = driver.not_delegated() else {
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
        assert!(matches!(enforcement.no_leaf, Some(NoLeaf::Shared { .. })));
    }
    // Nothing moved, nothing made.
    assert!(procs_of(&own).len() >= before.saturating_sub(2));
    assert!(fs::read_dir(&own)
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with("ark-")));
}
