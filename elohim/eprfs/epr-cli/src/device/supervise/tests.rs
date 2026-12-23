use super::*;
#[cfg(unix)]
use crate::fork_test::park_child_before_exec;

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    crate::fork_test::write_executable(&path, &format!("#!/bin/sh\n{body}\n"));
    path
}

/// A stand-in `systemd-run`: a copy of `/bin/sh` under that name (so `/proc/<pid>/exe` is
/// the copy, never `/bin/sh`), given `-c <body>` before ark. `exec "$0" "$@"` in the body
/// execs ark in the same pid, as `systemd-run --scope` does.
fn stand_in_scope(dir: &Path, body: &str) -> Scope {
    let systemd_run = dir.join("systemd-run");
    fs::copy("/bin/sh", &systemd_run).unwrap();
    crate::fork_test::settle_exec(&systemd_run, &["-c", ":"]);
    Scope {
        systemd_run,
        args: vec!["-c".into(), body.into()],
        runtime_dir: scope::runtime_dir_of(4242),
    }
}

#[test]
fn the_scoped_command_is_systemd_run_execing_ark_with_the_supervise_environment() {
    let dir = tempfile::tempdir().unwrap();
    let (manifest, berth, log) = (
        dir.path().join("manifest.json"),
        dir.path().join("berth.json"),
        dir.path().join("ark.log"),
    );
    let ark = Path::new("/opt/ark");
    let scope = Scope {
        systemd_run: PathBuf::from("/usr/bin/systemd-run"),
        args: ["--user", "--scope", "--description", "ark for d", "--"]
            .map(std::ffi::OsString::from)
            .to_vec(),
        runtime_dir: PathBuf::from("/run/user/4242"),
    };
    let scoped = ark_command(
        ark,
        Some(&scope),
        false,
        &manifest,
        &berth,
        dir.path(),
        &log,
    )
    .unwrap();
    let plain = ark_command(ark, None, false, &manifest, &berth, dir.path(), &log).unwrap();
    let args = |c: &Command| -> Vec<String> {
        c.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(scoped.get_program(), "/usr/bin/systemd-run");
    assert_eq!(plain.get_program(), ark);
    let run = vec![
        "run".to_owned(),
        "--manifest".to_owned(),
        manifest.display().to_string(),
        "--berth".to_owned(),
        berth.display().to_string(),
    ];
    let mut wrapped: Vec<String> = ["--user", "--scope", "--description", "ark for d", "--"]
        .map(str::to_owned)
        .to_vec();
    wrapped.push("/opt/ark".to_owned());
    wrapped.extend(run.clone());
    assert_eq!(args(&scoped), wrapped);
    assert_eq!(args(&plain), run);
    for command in [&scoped, &plain] {
        let envs: Vec<_> = command.get_envs().collect();
        assert!(envs.contains(&(
            std::ffi::OsStr::new("EPR_BIN_TOOLS"),
            Some(manifest.as_os_str())
        )));
        assert!(envs.contains(&(std::ffi::OsStr::new("EPR_BIN"), None)));
        assert!(envs.contains(&(std::ffi::OsStr::new("ARK_BIN"), None)));
        assert_eq!(command.get_current_dir(), Some(dir.path()));
    }
    // L: systemd-run reaches the manager by the derived runtime directory alone; a plain
    // start leaves both variables as supervise has them.
    let manager = |command: &Command, key: &str| {
        command
            .get_envs()
            .find(|(k, _)| *k == std::ffi::OsStr::new(key))
            .map(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
    };
    assert_eq!(
        manager(&scoped, "XDG_RUNTIME_DIR"),
        Some(Some("/run/user/4242".to_owned()))
    );
    assert_eq!(manager(&scoped, "DBUS_SESSION_BUS_ADDRESS"), Some(None));
    assert_eq!(manager(&plain, "XDG_RUNTIME_DIR"), None);
    assert_eq!(manager(&plain, "DBUS_SESSION_BUS_ADDRESS"), None);
}

/// W6: `start_ark` derives "replaces a scoped ark" from the previous record's `scoped`, and
/// only from it: a scoped previous ark yields the second line, an unscoped one or none does
/// not.
#[test]
fn start_ark_says_it_replaces_a_scoped_ark_only_from_the_previous_record() {
    for previous_scoped in [Some(true), Some(false), None] {
        let fixture = fixture(RECORDING_ARK);
        let previous = previous_scoped.map(|scoped| Started {
            scoped,
            ..Started::default()
        });
        let mut said = Vec::new();
        let started = start_ark(
            &mut said,
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Err("no systemd user manager here".to_owned()),
                decline: Decline::default(),
                marks: Marks::default(),
            },
            previous.as_ref(),
        )
        .unwrap()
        .unwrap();
        let said = String::from_utf8(said).unwrap();
        assert_eq!(
            said.contains("the ark this start replaces ran in a scope of its own"),
            previous_scoped == Some(true),
            "{previous_scoped:?}: {said}"
        );
        let cgroup = ark_cgroup(&fixture.data_root);
        stop_and_see_gone(&fixture, &started, &cgroup, false);
    }
}

/// L: a start records whether ark runs in a scope of its own, `--status` reads it, and a
/// start that comes up unscoped where the ark it replaces was scoped says so, and why, in a
/// line of its own (not the dropped-decline line).
#[test]
fn a_restart_that_comes_up_unscoped_after_a_scoped_ark_says_so_and_why() {
    for replaces_scoped in [true, false] {
        let fixture = fixture(RECORDING_ARK);
        let mut said = Vec::new();
        let started = start_ark_in(
            &mut said,
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Err("no systemd user manager here".to_owned()),
                decline: Decline::default(),
                marks: Marks::default(),
            },
            replaces_scoped,
        )
        .unwrap();
        assert!(!started.scoped);
        let recorded: Started =
            serde_json::from_slice(&fs::read(fixture.data_root.join("supervise.json")).unwrap())
                .unwrap();
        assert!(!recorded.scoped);
        let status = read_status(&fixture.data_root, &fixture.head).unwrap();
        assert!(status.running && !status.scoped);
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["scoped"], false);
        let said = String::from_utf8(said).unwrap();
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(
            lines[0],
            "device ark: ark runs without a cgroup of its own (no systemd user manager here)"
        );
        if replaces_scoped {
            assert_eq!(
                lines.get(1).copied(),
                Some(
                    "device ark: the ark this start replaces ran in a scope of its own; this \
                     one runs without one (no systemd user manager here)"
                ),
                "{said}"
            );
        }
        assert_eq!(lines.len(), if replaces_scoped { 2 } else { 1 }, "{said}");
        let cgroup = ark_cgroup(&fixture.data_root);
        stop_and_see_gone(&fixture, &started, &cgroup, false);
    }
    let old: Started = serde_json::from_str(
        r#"{"pid":1,"startTicks":2,"manifestCid":"c","ark":"/a","startedAtEpochMs":3}"#,
    )
    .unwrap();
    assert!(
        !old.scoped,
        "a record from before the field reads as not scoped"
    );
}

/// E1, E2: neither switch reaches ark from whoever ran supervise, scoped or plain; only this
/// start's own --no-enforcement sets `ARK_ENFORCEMENT=off`, and nothing ever sets the scope's.
#[test]
fn the_switches_never_reach_ark_by_environment_and_only_a_decline_sets_one() {
    let dir = tempfile::tempdir().unwrap();
    let (manifest, berth, log) = (
        dir.path().join("manifest.json"),
        dir.path().join("berth.json"),
        dir.path().join("ark.log"),
    );
    let scope = Scope {
        systemd_run: PathBuf::from("/usr/bin/systemd-run"),
        args: vec![],
        runtime_dir: scope::runtime_dir_of(4242),
    };
    for scoped in [None, Some(&scope)] {
        for declined in [false, true] {
            let command = ark_command(
                Path::new("/opt/ark"),
                scoped,
                declined,
                &manifest,
                &berth,
                dir.path(),
                &log,
            )
            .unwrap();
            let env = |key: &str| {
                command
                    .get_envs()
                    .find(|(k, _)| *k == std::ffi::OsStr::new(key))
                    .map(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
            };
            assert_eq!(env("EPR_ARK_SCOPE"), Some(None), "always removed");
            assert_eq!(
                env("ARK_ENFORCEMENT"),
                Some(declined.then(|| "off".to_owned())),
                "scoped {} declined {declined}",
                scoped.is_some()
            );
        }
    }
}

/// E2: the switches are arguments of the invocation that starts ark, and refused beside
/// --status or --stop (before anything is read or started).
#[test]
fn the_decline_arguments_belong_to_a_start() {
    for (args, flag) in [
        (["--no-enforcement", "--status"], "--no-enforcement"),
        (["--no-scope", "--stop"], "--no-scope"),
    ] {
        let args: Vec<String> = args.map(str::to_owned).to_vec();
        let refused = run(&args).unwrap_err();
        assert!(
            refused.contains(&format!("{flag} belongs to a supervise that starts ark")),
            "{refused}"
        );
    }
    assert!(usage().contains("--no-enforcement"));
    assert!(usage().contains("--no-scope"));
}

/// E3: a decline is not carried. A record written before the field existed reads as no
/// decline, and a start that drops an earlier decline says so in one line with the cure.
#[test]
fn a_decline_is_recorded_and_a_restart_that_drops_it_says_so() {
    let old: Started = serde_json::from_str(
        r#"{"pid":1,"startTicks":2,"manifestCid":"c","ark":"/a","startedAtEpochMs":3}"#,
    )
    .unwrap();
    assert_eq!(old.declined(), Decline::default());
    let both = Decline {
        enforcement: true,
        scope: true,
    };
    let record = Started {
        declined_enforcement: true,
        ..Started::default()
    };
    let json = serde_json::to_string(&record).unwrap();
    assert!(json.contains("\"declinedEnforcement\":true"), "{json}");
    assert!(!json.contains("declinedScope"), "{json}");

    assert_eq!(
        dropped_decline(Decline::default(), Decline::default()),
        None
    );
    assert_eq!(dropped_decline(both, both), None);
    let line = dropped_decline(both, Decline::default()).unwrap();
    assert!(!line.contains('\n'));
    assert!(
        line.contains("declined enforcement and the scope"),
        "{line}"
    );
    assert!(
        line.contains("decline again with `epr device supervise --no-enforcement --no-scope`"),
        "{line}"
    );
    let line = dropped_decline(
        both,
        Decline {
            enforcement: false,
            scope: true,
        },
    )
    .unwrap();
    assert!(
        line.contains("declined enforcement (--no-enforcement)"),
        "{line}"
    );
}

/// A data root and a stand-in ark for [`start_ark_in`]: a copy of `/bin/sh` named `ark`
/// that runs `<data_root>/run` (its first argument), so `/proc/<pid>/exe` is the stand-in
/// itself, as it is for the real ark. `run` is `body`.
struct Fixture {
    _bin: tempfile::TempDir,
    _root: tempfile::TempDir,
    ark: PathBuf,
    data_root: PathBuf,
    head: RuntimeManifest,
    head_cid: String,
}

fn fixture(body: &str) -> Fixture {
    let bin = tempfile::tempdir().unwrap();
    let ark = bin.path().join("ark");
    fs::copy("/bin/sh", &ark).unwrap();
    crate::fork_test::settle_exec(&ark, &["-c", ":"]);
    let root = tempfile::tempdir().unwrap();
    let data_root = root.path().join("device");
    fs::create_dir(&data_root).unwrap();
    script(&data_root, "run", body);
    // The stand-in never reads its manifest; the head only has to be one ark accepts.
    let head = RuntimeManifest {
        processes: vec![ark_core::ChildSpec {
            name: "child".into(),
            kind: ark_core::manifest::ProcessKind::Native,
            artifact: ArtifactRef::Pinned {
                cid: None,
                sha256: "0".repeat(64),
                bytes: None,
            },
            argv: vec!["{artifact}".into()],
            ..ark_core::ChildSpec::default()
        }],
        ..RuntimeManifest::default()
    };
    let head_cid = head.cid().unwrap();
    Fixture {
        _bin: bin,
        _root: root,
        ark,
        data_root,
        head,
        head_cid,
    }
}

/// A stand-in ark that records itself, then runs until SIGTERM.
const RECORDING_ARK: &str = "echo \"$$\" > \"$PWD/pid\"\n\
     cut -d' ' -f6 /proc/$$/stat > \"$PWD/sid\"\n\
     cat /proc/$$/cgroup > \"$PWD/cgroup\"\n\
     tr '\\0' '\\n' < /proc/$$/environ > \"$PWD/environ\"\n\
     readlink /proc/$$/fd/0 > \"$PWD/stdin\"\n\
     echo \"$@\" > \"$PWD/argv\"\n\
     trap 'echo stopped > \"$PWD/stopped\"; exit 0' TERM\n\
     while :; do sleep 0.1; done";

fn own_cgroup() -> String {
    let own = fs::read_to_string("/proc/self/cgroup").unwrap();
    own.lines()
        .find_map(|l| l.strip_prefix("0::"))
        .unwrap()
        .to_owned()
}

/// The cgroup the stand-in ark recorded for itself.
fn ark_cgroup(data_root: &Path) -> String {
    let cgroup = fs::read_to_string(data_root.join("cgroup")).unwrap();
    cgroup
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .unwrap()
        .to_owned()
}

/// Stop the stand-in through `stop_ark` and see it gone (and its scope collected).
fn stop_and_see_gone(fixture: &Fixture, started: &Started, cgroup: &str, scoped: bool) {
    stop_ark(&fixture.data_root, started, &mut StopRecord::default()).unwrap();
    let read = |name: &str| fs::read_to_string(fixture.data_root.join(name)).unwrap();
    assert_eq!(read("stopped").trim(), "stopped");
    assert!(running(&fixture.data_root).unwrap().is_none());
    if scoped {
        let dir = PathBuf::from(format!("/sys/fs/cgroup{cgroup}"));
        let deadline = Instant::now() + Duration::from_secs(10);
        while dir.exists() {
            assert!(Instant::now() < deadline, "{} outlived ark", dir.display());
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// No process left running a stand-in at `path`.
fn none_runs(path: &Path) -> bool {
    let want = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .all(|entry| fs::read_link(entry.path().join("exe")).map_or(true, |exe| exe != want))
}

/// What every start must show, scoped or not: the recorded pid and start tick are ark's,
/// ark leads its own session, sees the supervise environment, reads /dev/null, and was given
/// its manifest.
fn assert_ark_itself(fixture: &Fixture, started: &Started) {
    let read = |name: &str| fs::read_to_string(fixture.data_root.join(name)).unwrap();
    assert_eq!(read("pid").trim(), started.pid.to_string());
    assert_eq!(
        read("sid").trim(),
        started.pid.to_string(),
        "ark leads its session"
    );
    assert!(scope::runs_binary(started.pid, &fixture.ark));
    assert_eq!(
        proc_stat(started.pid).map(|(_, t)| t),
        Some(started.start_ticks)
    );
    let recorded: Started =
        serde_json::from_slice(&fs::read(fixture.data_root.join("supervise.json")).unwrap())
            .unwrap();
    assert_eq!(recorded.pid, started.pid);
    assert_eq!(recorded.scoped, started.scoped);
    let environ = read("environ");
    let tools = format!(
        "EPR_BIN_TOOLS={}",
        fixture.data_root.join("manifest.json").display()
    );
    assert!(environ.lines().any(|line| line == tools), "{environ}");
    assert!(!environ.lines().any(|line| line.starts_with("EPR_BIN=")));
    assert!(!environ.lines().any(|line| line.starts_with("ARK_BIN=")));
    assert_eq!(read("stdin").trim(), "/dev/null");
    assert!(read("argv").starts_with("--manifest "));
}

/// One plain start and stop through the seam `supervise` uses; it holds on every host. The
/// start says in one line why it has no scope, the recorded pid is ark itself, it stays in
/// supervise's own cgroup, and a stop ends it.
#[test]
fn start_ark_records_ark_itself_when_it_starts_plainly() {
    let fixture = fixture(RECORDING_ARK);
    let mut said = Vec::new();
    let started = start_ark_in(
        &mut said,
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Err("declined by the test".to_owned()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    assert!(!started.scoped);
    assert_eq!(
        String::from_utf8(said).unwrap(),
        "device ark: ark runs without a cgroup of its own (declined by the test)\n"
    );
    assert_ark_itself(&fixture, &started);
    let cgroup = ark_cgroup(&fixture.data_root);
    assert_eq!(
        cgroup,
        own_cgroup(),
        "a plain ark stays where supervise runs"
    );
    stop_and_see_gone(&fixture, &started, &cgroup, false);
}

/// One start under this host's real scope decision, where a scope is taken; where none is
/// (no user manager, no linger), it says so in one line and does not run. Containment is
/// proven by membership, not by a unit's name: the pid's own cgroup is in a `.scope` that is
/// not this test's, and that scope's `cgroup.procs` lists the pid. A stop ends ark and the
/// scope is collected.
#[test]
fn start_ark_runs_ark_in_a_scope_of_its_own_where_one_is_taken() {
    let scope = match delegated_scope(&Host::here(), "ark for a test") {
        Ok(scope) => scope,
        Err(why) => {
            eprintln!("start_ark scoped: not run, this host takes no scope ({why})");
            return;
        }
    };
    let fixture = fixture(RECORDING_ARK);
    let mut said = Vec::new();
    let started = start_ark_in(
        &mut said,
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Ok(scope),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    let live = fs::read_to_string(format!("/proc/{}/cgroup", started.pid)).unwrap();
    let live = live
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .unwrap()
        .to_owned();
    let contained = || {
        assert!(started.scoped);
        assert_eq!(
            String::from_utf8(said.clone()).unwrap(),
            "",
            "a scoped start says nothing"
        );
        assert_ark_itself(&fixture, &started);
        let scope = live
            .match_indices('/')
            .map(|(at, _)| &live[..at])
            .chain(std::iter::once(live.as_str()))
            .find(|prefix| prefix.ends_with(".scope"))
            .unwrap_or_else(|| panic!("{live} is in no .scope"));
        let own = own_cgroup();
        assert!(
            own != scope && !own.starts_with(&format!("{scope}/")),
            "{scope} is this test's own ({own})"
        );
        let procs = fs::read_to_string(format!("/sys/fs/cgroup{scope}/cgroup.procs")).unwrap();
        assert!(
            procs.lines().any(|pid| pid == started.pid.to_string()),
            "{scope}/cgroup.procs does not list {}: {procs}",
            started.pid
        );
    };
    let held = std::panic::catch_unwind(std::panic::AssertUnwindSafe(contained));
    eprintln!("start_ark scoped: pid {} cgroup {live}", started.pid);
    stop_and_see_gone(&fixture, &started, &live, true);
    if let Err(panic) = held {
        std::panic::resume_unwind(panic);
    }
}

/// A scope whose `systemd-run` exits before ark ran fails the scope, and ark then starts
/// plainly: the recorded pid is the plain ark, in supervise's own cgroup.
#[test]
fn a_systemd_run_that_exits_before_ark_ran_is_followed_by_a_plain_start() {
    let fixture = fixture(RECORDING_ARK);
    let stand_in = tempfile::tempdir().unwrap();
    let scope = stand_in_scope(stand_in.path(), "exit 7");
    let mut said = Vec::new();
    let started = start_ark_in(
        &mut said,
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Ok(scope.clone()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    assert!(scope::runs_binary(started.pid, &fixture.ark));
    let cgroup = ark_cgroup(&fixture.data_root);
    assert_eq!(
        cgroup,
        own_cgroup(),
        "the plain start stays where supervise runs"
    );
    assert!(none_runs(&scope.systemd_run));
    let said = String::from_utf8(said).unwrap();
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(
        said.starts_with(
            "device ark: ark runs without a cgroup of its own (systemd-run exited exit status: \
             7 before ark ran"
        ),
        "{said}"
    );
    stop_and_see_gone(&fixture, &started, &cgroup, false);
}

/// M: a scope failure quotes what `systemd-run` itself said this start, never an earlier
/// line of ark.log.
#[test]
fn a_scope_failure_quotes_systemd_run_and_never_arks_log() {
    let fixture = fixture(RECORDING_ARK);
    fs::write(
        fixture.data_root.join("ark.log"),
        "an earlier ark said this\nand this\n",
    )
    .unwrap();
    let stand_in = tempfile::tempdir().unwrap();
    let scope = stand_in_scope(
        stand_in.path(),
        "echo 'Failed to start transient scope unit: Access denied' >&2; exit 1",
    );
    let mut said = Vec::new();
    let started = start_ark_in(
        &mut said,
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Ok(scope),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    let said = String::from_utf8(said).unwrap();
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(
        said.contains("Failed to start transient scope unit: Access denied"),
        "{said}"
    );
    assert!(!said.contains("earlier ark"), "{said}");
    assert!(!said.contains("and this"), "{said}");
    let cgroup = ark_cgroup(&fixture.data_root);
    stop_and_see_gone(&fixture, &started, &cgroup, false);
}

/// A fixture `/proc`: each entry is (who, cgroup, parent pid).
fn proc_tree(entries: &[(&str, &str, u32)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for (who, cgroup, ppid) in entries {
        let dir = root.path().join(who);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("cgroup"), format!("0::{cgroup}\n")).unwrap();
        fs::write(
            dir.join("status"),
            format!("Name:\tx\nState:\tS\nPPid:\t{ppid}\n"),
        )
        .unwrap();
    }
    root
}

/// J: descent from the running ark, read from fixture `/proc` trees: inside its scope (only
/// when it is scoped), below it by `PPid`, or neither.
#[test]
fn a_child_of_ark_is_found_by_its_scope_or_its_ancestry() {
    const SCOPE: &str = "/user.slice/user-4242.slice/user@4242.service/app.slice/run-p100.scope";
    let ark = |scoped| Started {
        pid: 100,
        scoped,
        ..Started::default()
    };
    // Inside the scope, in a leaf of its own, with no ancestry through ark (it was moved).
    let inside = proc_tree(&[
        ("self", &format!("{SCOPE}/children/peer"), 50),
        ("50", "/elsewhere", 1),
        ("100", &format!("{SCOPE}/ark"), 1),
    ]);
    assert_eq!(ark_above(inside.path(), &ark(true)), Some(100));
    assert_eq!(
        ark_above(inside.path(), &ark(false)),
        None,
        "the cgroup counts only for a scoped ark"
    );
    // Outside any scope, but ark is a grandparent.
    let below = proc_tree(&[
        ("self", "/user.slice/session-3.scope", 70),
        ("70", "/user.slice/session-3.scope", 100),
        ("100", "/user.slice/session-3.scope", 1),
    ]);
    assert_eq!(ark_above(below.path(), &ark(false)), Some(100));
    // Neither: another scope, and an ancestry that ends at init.
    let neither = proc_tree(&[
        ("self", "/user.slice/session-4.scope", 70),
        ("70", "/user.slice/session-4.scope", 1),
        ("100", SCOPE, 1),
    ]);
    assert_eq!(ark_above(neither.path(), &ark(true)), None);
    // A cgroup that only shares a prefix with the scope's name is not inside it.
    let prefix = proc_tree(&[("self", &format!("{SCOPE}-other"), 1), ("100", SCOPE, 1)]);
    assert_eq!(ark_above(prefix.path(), &ark(true)), None);
}

/// Give the fixture's `self` a pid, a parent and a process group (`NSpgid:`).
fn as_self(root: &Path, pid: u32, ppid: u32, group: u32) {
    fs::write(
        root.join("self/status"),
        format!("Name:\tx\nState:\tS\nPid:\t{pid}\nPPid:\t{ppid}\nNSpgid:\t{group}\n"),
    )
    .unwrap();
}

/// Z, AE: the leaf rule. A leaf of this ark, or below one, is killed with its child and on
/// every stop; the holder itself, ark's own supervisor leaf, a sibling cgroup, another
/// berth's leaf and an ark with no supervisor leaf of its own are not leaves of this ark.
#[test]
fn a_leaf_of_this_ark_is_known_by_its_prefix_beside_the_supervisor_leaf() {
    const SCOPE: &str = "/user.slice/user@4242.service/app.slice/run-p100.scope";
    let ark = Started {
        pid: 100,
        scoped: true,
        ..Started::default()
    };
    let sup = format!("{SCOPE}/ark-ab-supervisor");
    let leaf = |own: &str, ark_cgroup: &str| {
        let tree = proc_tree(&[("self", own, 1), ("100", ark_cgroup, 1)]);
        in_arks_leaf(tree.path(), &ark)
    };
    assert!(!leaf("/user.slice/session-3.scope", &sup));
    assert!(leaf(&format!("{SCOPE}/ark-ab-peer-0"), &sup));
    assert!(leaf(&format!("{SCOPE}/ark-ab-peer-0/x"), &sup));
    assert!(leaf(
        "/x.slice/y.service/ark-ab-carry-watch",
        "/x.slice/y.service/ark-ab-supervisor"
    ));
    assert!(!leaf(SCOPE, &sup), "the holder");
    assert!(!leaf(&sup, &sup), "ark's own leaf");
    assert!(!leaf(&format!("{SCOPE}/other"), &sup), "a sibling");
    assert!(
        !leaf(&format!("{SCOPE}/ark-cd-peer-0"), &sup),
        "another berth"
    );
    assert!(!leaf(&format!("{SCOPE}-other/ark-ab-peer-0"), &sup));
    assert!(!leaf("/x.slice", "/x.slice/y.service/ark-ab-supervisor"));
    assert!(!leaf(
        "/user.slice/session-3.scope",
        "/user.slice/session-3.scope"
    ));
}

/// AE 3: the ids come from `stat`, all in one namespace, read after the command name's last
/// `) `; a `status` that says otherwise (another namespace's `NSpgid`) is not read.
#[test]
fn the_ids_are_read_from_stat_in_one_namespace() {
    let tree = proc_ids(&[("self", 70, 100, 70, "/s")]);
    fs::write(
        tree.path().join("self/status"),
        "Pid:\t9\nPPid:\t9\nNSpgid:\t9 70\n",
    )
    .unwrap();
    assert_eq!(stat_ids(tree.path(), "self"), Some((70, 100, 70)));
    assert_eq!(stat_ids(tree.path(), "absent"), None);
}

/// Z step 4: authority asks "is the asker one of ark's children". A deferred worker, once
/// its parent exited, is adopted by ark (a subreaper) and is one; under an unscoped ark and
/// under a scoped ark whose holder it sits in, its inherited `ARK_BIN` is ignored with the
/// line, never honoured and never a reason to refuse.
#[test]
fn a_deferred_worker_is_a_child_of_ark_scoped_or_not() {
    const SCOPE: &str = "/user.slice/user@4242.service/app.slice/run-p100.scope";
    let data_root = tempfile::tempdir().unwrap();
    let recorded = data_root.path().join("recorded-ark");
    fs::copy("/bin/true", &recorded).unwrap();
    let named = data_root.path().join("named-ark");
    fs::copy("/bin/true", &named).unwrap();
    for (scoped, own, arks) in [
        (
            false,
            "/user.slice/session-3.scope".to_owned(),
            "/user.slice/session-3.scope".to_owned(),
        ),
        (true, SCOPE.to_owned(), format!("{SCOPE}/ark-ab-supervisor")),
    ] {
        let ark = Started {
            pid: 100,
            scoped,
            ark: recorded.clone(),
            ..Started::default()
        };
        write_atomic(
            &data_root.path().join("supervise.json"),
            &serde_json::to_vec(&ark).unwrap(),
        )
        .unwrap();
        let worker = proc_tree(&[("self", &own, 100), ("100", &arks, 1)]);
        as_self(worker.path(), 300, 100, 300);
        let (chosen, said) = landing_ark(
            data_root.path(),
            Some(named.clone().into_os_string()),
            Ok(None),
        )
        .unwrap();
        assert_eq!(chosen.path, recorded, "scoped={scoped}");
        assert!(
            said.as_deref()
                .is_some_and(|s| s.contains("ARK_BIN=") && s.contains("ignored")),
            "scoped={scoped}: {said:?}"
        );
        // AE: the worker is a child of ark by adoption, which the rule alone would carry;
        // the code path knows it is the worker, and the worker restarts in place.
        let worker_ids = proc_ids(&[("self", 300, 100, 300, &own), ("100", 100, 1, 100, &arks)]);
        assert_eq!(under_arks_stop(worker_ids.path(), &ark), Some(100));
        let mut unreachable = Host::here();
        unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
        assert_eq!(
            carry_from_under_ark(
                worker_ids.path(),
                &unreachable,
                &ark,
                Caller::Worker,
                Some(9),
                &[]
            ),
            Ok(None),
            "scoped={scoped}"
        );
    }
}

/// A fixture `/proc` whose every entry carries its ids in one namespace, as `/proc/<pid>/stat`
/// does (and, for the readers that still use it, `status`): (who, pid, parent, group, cgroup).
fn proc_ids(entries: &[(&str, u32, u32, u32, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for (who, pid, ppid, group, cgroup) in entries {
        let dir = root.path().join(who);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("cgroup"), format!("0::{cgroup}\n")).unwrap();
        fs::write(
            dir.join("status"),
            format!("Name:\tx\nState:\tS\nPid:\t{pid}\nPPid:\t{ppid}\nNSpgid:\t{group}\n"),
        )
        .unwrap();
        fs::write(
            dir.join("stat"),
            format!("{pid} (a name) with) S {ppid} {group} {group} 0 -1 0 0 0 0 0\n"),
        )
        .unwrap();
    }
    root
}

/// AE: the hand path's fixtures. A scoped ark 100 whose supervisor leaf holds its unbounded
/// children; the reachable manager is absent, so "carried" shows as the refusal before the
/// stop and "in place" as `Ok(None)`.
const AE_SCOPE: &str = "/user.slice/user@4242.service/app.slice/run-p100.scope";

fn ae_sup() -> String {
    format!("{AE_SCOPE}/ark-ab-supervisor")
}

fn ae_hand(tree: &tempfile::TempDir) -> Result<Option<Carried>, String> {
    let ark = Started {
        pid: 100,
        scoped: true,
        ..Started::default()
    };
    let mut unreachable = Host::here();
    unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
    carry_from_under_ark(
        tree.path(),
        &unreachable,
        &ark,
        Caller::InLine,
        Some(9),
        &[],
    )
}

/// AE: a grandchild under an unbounded declared child (ark's group, the supervisor leaf) is
/// carried: a declared child told to stop commonly takes its descendants with it (s9
/// run.log, AE step 1: the watcher pass SIGKILLed the caller).
#[test]
fn a_grandchild_under_an_unbounded_child_is_carried() {
    let sup = ae_sup();
    let tree = proc_ids(&[
        ("self", 90, 80, 100, &sup),
        ("80", 80, 70, 100, &sup),
        ("70", 70, 100, 100, &sup),
        ("100", 100, 1, 100, &sup),
    ]);
    assert!(ae_hand(&tree).is_err(), "{:?}", ae_hand(&tree));
}

/// AE: a direct child of ark is carried with no passport naming it.
#[test]
fn a_direct_child_is_carried_without_a_passport() {
    let sup = ae_sup();
    let tree = proc_ids(&[("self", 70, 100, 100, &sup), ("100", 100, 1, 100, &sup)]);
    assert!(ae_hand(&tree).is_err(), "{:?}", ae_hand(&tree));
}

/// AE: a process whose group is led by a child of ark is carried, though it left ark's tree
/// and cgroup.
#[test]
fn a_group_led_by_a_child_of_ark_is_carried() {
    let sup = ae_sup();
    let tree = proc_ids(&[
        ("self", 75, 1, 70, "/user.slice/elsewhere.scope"),
        ("70", 70, 100, 70, &format!("{AE_SCOPE}/ark-ab-peer-0")),
        ("100", 100, 1, 100, &sup),
    ]);
    assert!(ae_hand(&tree).is_err(), "{:?}", ae_hand(&tree));
}

/// AE, Z5(c): a shell in the holder cgroup, outside ark's tree, stays in place.
#[test]
fn a_shell_in_the_holder_outside_arks_tree_is_not_carried() {
    let sup = ae_sup();
    let tree = proc_ids(&[
        ("self", 60, 50, 50, AE_SCOPE),
        ("50", 50, 1, 50, AE_SCOPE),
        ("100", 100, 1, 100, &sup),
    ]);
    assert_eq!(ae_hand(&tree), Ok(None));
}

/// AE 4: a deferral asked from a leaf of this ark (a bounded child) is carried at the ask, or
/// refused there when no manager can carry it; one asked from ark's supervisor leaf (an
/// unbounded child) waits in its worker as before.
#[test]
fn a_deferral_from_a_bounded_childs_leaf_is_carried_or_refused_at_the_ask() {
    let sup = ae_sup();
    let ark = Started {
        pid: 100,
        scoped: true,
        ..Started::default()
    };
    let mut unreachable = Host::here();
    unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
    let bounded = proc_ids(&[
        ("self", 71, 70, 70, &format!("{AE_SCOPE}/ark-ab-c9-child-0")),
        ("100", 100, 1, 100, &sup),
    ]);
    let refused = defer_from_leaf(bounded.path(), &unreachable, &ark, Some(9), &[]).unwrap_err();
    assert!(
        refused.starts_with("REFUSED: this runs in a leaf of ark pid 100, which ark kills"),
        "{refused}"
    );
    assert!(refused.contains("no systemd user manager"), "{refused}");
    let unbounded = proc_ids(&[("self", 71, 70, 100, &sup), ("100", 100, 1, 100, &sup)]);
    assert_eq!(
        defer_from_leaf(unbounded.path(), &unreachable, &ark, Some(9), &[]),
        Ok(None)
    );
}

/// AE 5: a carried caller's own decline flags are said, in one line, not to be carried; a
/// caller that asked for none hears nothing.
#[test]
fn a_carried_callers_decline_is_said_not_to_be_carried() {
    let scope = Decline {
        enforcement: false,
        scope: true,
    };
    assert_eq!(
        uncarried_decline(Some(scope), Decline::default()).unwrap(),
        "device ark: --no-scope not carried: the carried restart keeps what the record \
         declines (enforcement on and the scope by detection)"
    );
    assert_eq!(uncarried_decline(Some(Decline::default()), scope), None);
    assert_eq!(uncarried_decline(None, scope), None);
}

/// R: the refusal says the ark keeps running, the landed binary waits, and the way out.
#[test]
fn a_restart_that_would_die_with_ark_is_refused_in_one_line() {
    assert_eq!(
        refuse_dying_line(
            100,
            "no systemd user manager: /run/user/1/systemd/private is not a socket"
        ),
        "REFUSED: this runs under ark pid 100, which would stop it with itself, and no user \
         manager can carry the restart (no systemd user manager: /run/user/1/systemd/private \
         is not a socket); the ark keeps running and the landed binary waits; run `epr \
         device supervise` from outside ark"
    );
    let below = proc_ids(&[("self", 70, 100, 70, "/s"), ("100", 100, 1, 100, "/s")]);
    let ark = Started {
        pid: 100,
        ..Started::default()
    };
    let mut unreachable = Host::here();
    unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
    let refused = carry_from_under_ark(
        below.path(),
        &unreachable,
        &ark,
        Caller::InLine,
        Some(9),
        &[],
    )
    .unwrap_err();
    assert!(
        refused.starts_with("REFUSED: this runs under ark pid 100"),
        "{refused}"
    );
    let outside = proc_ids(&[("self", 60, 1, 60, "/t"), ("100", 100, 1, 100, "/s")]);
    assert_eq!(
        carry_from_under_ark(
            outside.path(),
            &unreachable,
            &ark,
            Caller::InLine,
            Some(9),
            &[]
        )
        .unwrap(),
        None
    );
}

/// J: the refusal is one line naming the ark pid and what was asked; a child asking for
/// nothing (a bare supervise) is never refused.
#[test]
fn a_child_of_ark_is_refused_what_only_an_outsider_may_ask() {
    let below = proc_tree(&[("self", "/s", 100), ("100", "/s", 1)]);
    let ark = Started {
        pid: 100,
        ..Started::default()
    };
    let both = Decline {
        enforcement: true,
        scope: true,
    };
    let refused = refuse_from_under_ark(below.path(), &ark, both, true, false).unwrap_err();
    assert_eq!(
        refused,
        "REFUSED: this runs under ark pid 100, and a child of ark may not ask for \
         --no-enforcement or --no-scope or ARK_BIN; run it from outside ark"
    );
    assert_eq!(
        refuse_child_line(100, &["ARK_BIN"]),
        "REFUSED: this runs under ark pid 100, and a child of ark may not ask for ARK_BIN; \
         run it from outside ark"
    );
    refuse_from_under_ark(below.path(), &ark, Decline::default(), false, false).unwrap();
    let outside = proc_tree(&[("self", "/t", 1), ("100", "/s", 1)]);
    refuse_from_under_ark(outside.path(), &ark, both, true, false).unwrap();
}

/// Y step 2: a child of ark naming `--root` is refused by the same guard, in the same line,
/// as `--no-enforcement` and `ARK_BIN`; from outside ark `--root` is taken.
#[test]
fn a_child_of_ark_may_not_name_the_root() {
    let below = proc_tree(&[("self", "/s", 100), ("100", "/s", 1)]);
    let outside = proc_tree(&[("self", "/t", 1), ("100", "/s", 1)]);
    let ark = Started {
        pid: 100,
        ..Started::default()
    };
    assert_eq!(
        refuse_from_under_ark(below.path(), &ark, Decline::default(), false, true).unwrap_err(),
        "REFUSED: this runs under ark pid 100, and a child of ark may not ask for --root; \
         run it from outside ark"
    );
    refuse_from_under_ark(outside.path(), &ark, Decline::default(), false, true).unwrap();
}

/// AC step 2: from under ark the decline asked is `None`, so the record's stands; from
/// outside it is the one asked.
#[test]
fn a_supervise_from_under_ark_keeps_the_recorded_decline() {
    let below = proc_tree(&[("self", "/s", 100), ("100", "/s", 1)]);
    let outside = proc_tree(&[("self", "/t", 1), ("100", "/s", 1)]);
    let ark = Started {
        pid: 100,
        ..Started::default()
    };
    let asked = Some(Decline::default());
    assert_eq!(asked_decline(below.path(), &ark, asked), None);
    assert_eq!(asked_decline(outside.path(), &ark, asked), asked);
}

/// AA steps 1 and 2: a refusal before anything stopped is a note naming the reason and the
/// ark that still runs, never degraded and never "after the old ark stopped"; a carried
/// restart names its unit and never reads as "did not restart".
#[test]
fn a_refused_or_carried_row_reads_as_what_happened() {
    let row = |outcome: &str, reason: &str| {
        let mut row = receipt::Row::new("landing", None, None);
        row.at = "T".into();
        row.outcome = outcome.into();
        row.reason = Some(reason.into());
        row
    };
    match note_for(&row("refused", "REFUSED: no manager"), Some(7)) {
        RestartNote::Note(note) => assert_eq!(
            note,
            " (the landing at T was refused before anything stopped: REFUSED: no manager; \
             ark pid 7 still runs)"
        ),
        _ => panic!("a refusal is a note"),
    }
    match note_for(&row("carried", "epr-device-restart-1-2.service"), Some(7)) {
        RestartNote::Note(note) => assert_eq!(
            note,
            " (the landing at T was carried by user unit epr-device-restart-1-2.service)"
        ),
        _ => panic!("a carry is a note"),
    }
    // The arms that were there stay: a failure after the stop is degraded.
    assert!(matches!(
        note_for(&row("failed", "x"), None),
        RestartNote::Degraded { .. }
    ));
}

/// AB 3 and 6: a carry is refused before the stop when this epr was replaced on disk or is
/// not executable, and when its own start tick is unreadable.
#[test]
fn a_carry_that_cannot_run_is_refused_before_the_stop() {
    let dir = tempfile::tempdir().unwrap();
    let replaced = dir.path().join("epr (deleted)");
    fs::copy("/bin/true", &replaced).unwrap();
    assert!(carry_exe(replaced)
        .unwrap_err()
        .contains("replaced on disk"));
    let plain = dir.path().join("plain");
    fs::write(&plain, b"x").unwrap();
    assert!(carry_exe(plain)
        .unwrap_err()
        .contains("not an executable file"));
    let elf = dir.path().join("epr");
    fs::copy("/bin/true", &elf).unwrap();
    assert_eq!(carry_exe(elf.clone()).unwrap(), elf);
    let below = proc_ids(&[("self", 70, 100, 70, "/s"), ("100", 100, 1, 100, "/s")]);
    let ark = Started {
        pid: 100,
        ..Started::default()
    };
    let refused =
        carry_from_under_ark(below.path(), &Host::here(), &ark, Caller::InLine, None, &[])
            .unwrap_err();
    assert!(refused.contains("start tick is unreadable"), "{refused}");
    assert!(
        refused.starts_with("REFUSED: this runs under ark pid 100"),
        "{refused}"
    );
}

/// AJ 3: `carry_from_under_ark` hands the unit this epr only through `carry_exe`: an epr
/// replaced on disk is refused for that, before any host is asked to carry it.
#[test]
fn a_carry_from_under_ark_refuses_an_epr_replaced_on_disk() {
    let below = proc_ids(&[("self", 70, 100, 70, "/s"), ("100", 100, 1, 100, "/s")]);
    let ark = Started {
        pid: 100,
        ..Started::default()
    };
    let mut unreachable = Host::here();
    unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
    let refused = with_own_exe(PathBuf::from("/gone/epr (deleted)"), || {
        carry_from_under_ark(
            below.path(),
            &unreachable,
            &ark,
            Caller::InLine,
            Some(9),
            &[],
        )
    })
    .unwrap_err();
    assert!(
        refused.contains("this epr (/gone/epr (deleted)) was replaced on disk"),
        "{refused}"
    );
}

/// AJ 3: the hand path's carry (what `supervise` runs under ark) writes its refusal down
/// through `record_hand_carry` before anything stops.
#[test]
fn a_hand_supervise_under_ark_writes_its_carry_down() {
    let below = proc_ids(&[("self", 70, 100, 70, "/s"), ("100", 100, 1, 100, "/s")]);
    let ark = Started {
        pid: 100,
        ..Started::default()
    };
    let mut unreachable = Host::here();
    unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
    let data_root = tempfile::tempdir().unwrap();
    let refused = hand_carry(
        below.path(),
        &unreachable,
        data_root.path(),
        &ark,
        "bafy-head",
        "hand",
        false,
    )
    .unwrap_err();
    assert!(
        refused.starts_with("REFUSED: this runs under ark pid 100"),
        "{refused}"
    );
    let row = receipt::newest(data_root.path()).unwrap();
    assert_eq!(
        (row.outcome.as_str(), row.reason.as_deref()),
        ("refused", Some(refused.as_str()))
    );
    let outside = proc_ids(&[("self", 60, 1, 60, "/t"), ("100", 100, 1, 100, "/s")]);
    let quiet = tempfile::tempdir().unwrap();
    assert_eq!(
        hand_carry(
            outside.path(),
            &unreachable,
            quiet.path(),
            &ark,
            "bafy-head",
            "hand",
            false
        ),
        Ok(None)
    );
    assert!(receipt::newest(quiet.path()).is_none());
}

/// AN: a FIFO planted at the worker's log, with no reader, never blocks the open (bounded
/// by a timeout so a regression fails instead of hanging): the output goes nowhere and the
/// worker is still spawned. A unit whose receipt is such a FIFO says so in its refusal.
#[test]
fn a_fifo_at_the_workers_log_never_blocks_the_worker() {
    let root = tempfile::tempdir().unwrap();
    let fifo = root.path().join(WORKER_LOG);
    let c = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a NUL-terminated path and a mode.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let dir = root.path().to_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let (out, err) = worker_output(Some(dir));
        let status = Command::new("/bin/true")
            .stdout(out)
            .stderr(err)
            .status()
            .map(|s| s.success());
        let _ = tx.send(status);
    });
    let ran = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("a FIFO at restart-after.log blocked the worker's open");
    assert_eq!(ran.ok(), Some(true), "the worker still runs");
    let said = not_handed_over(
        "epr-device-restart-1-2",
        Some("/d/restarts.jsonl is not a regular file"),
    );
    assert_eq!(
        said,
        "REFUSED: the restart receipt cannot be read (/d/restarts.jsonl is not a regular \
         file), so no carried row hands epr-device-restart-1-2.service this restart; nothing \
         was stopped"
    );
}

/// AJ 6: the worker's output file is never reached through a symlink; one there sends the
/// output nowhere, and the worker still runs.
#[test]
fn the_deferred_workers_output_never_follows_a_symlink() {
    let root = tempfile::tempdir().unwrap();
    let elsewhere = root.path().join("elsewhere");
    fs::write(&elsewhere, "").unwrap();
    std::os::unix::fs::symlink(&elsewhere, root.path().join(WORKER_LOG)).unwrap();
    let (out, err) = worker_output(Some(root.path().to_owned()));
    let status = Command::new("/bin/sh")
        .args(["-c", "echo said; echo failed >&2"])
        .stdout(out)
        .stderr(err)
        .status()
        .unwrap();
    assert!(status.success(), "the worker runs whatever its output does");
    assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "");
}

/// AJ 7: a carried restart keeps the record's declines, so naming one beside `--carried` is
/// refused at parsing, never dropped.
#[test]
fn a_carried_restart_refuses_a_decline_beside_it() {
    let data_root = tempfile::tempdir().unwrap();
    for flag in ["--no-enforcement", "--no-scope"] {
        let args: Vec<String> = [
            "--data-root",
            &data_root.path().display().to_string(),
            "--carried",
            "hand",
            "--expect-head",
            "bafy-head",
            "--wait-pid",
            "1",
            "--wait-start",
            "1",
            flag,
        ]
        .map(str::to_owned)
        .to_vec();
        let refused = run(&args).unwrap_err();
        assert!(
            refused.contains(&format!(
                "{flag} does not belong to a carried restart, which keeps the declines its \
                 asker's ark was started with"
            )),
            "{refused}"
        );
    }
    assert!(receipt::newest(data_root.path()).is_none());
}

/// AA step 3: the hand path's carry writes `carried` naming the unit, or `refused` with the
/// line, as the landing path does; nothing to carry writes nothing.
#[test]
fn the_hand_paths_carry_is_written_down() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(record_hand_carry(dir.path(), "hand", Ok(None)), Ok(None));
    assert_eq!(receipt::count(dir.path()), 0);
    let refused = record_hand_carry(dir.path(), "arrival", Err("REFUSED: x".into()));
    assert_eq!(refused, Err("REFUSED: x".to_owned()));
    let row = receipt::newest(dir.path()).unwrap();
    assert_eq!(
        (
            row.trigger.as_str(),
            row.outcome.as_str(),
            row.reason.as_deref()
        ),
        ("arrival", "refused", Some("REFUSED: x"))
    );
    let carried = record_hand_carry(
        dir.path(),
        "hand",
        Ok(Some(Carried {
            line: "said".into(),
            unit: "u.service".into(),
        })),
    );
    assert_eq!(carried, Ok(Some("said".to_owned())));
    let row = receipt::newest(dir.path()).unwrap();
    assert_eq!(
        (row.outcome.as_str(), row.reason.as_deref()),
        ("carried", Some("u.service"))
    );
}

/// AA step 4: the final row a carried `device supervise` writes when supervise wrote none.
#[test]
fn a_carried_supervise_says_how_it_ended() {
    let ok: Outcome<ExitCode> = Ok(ExitCode::SUCCESS);
    let err: Outcome<ExitCode> = Err("REFUSED: y".into());
    let none = StopRecord::default();
    let ark = |pid| {
        let mut record = StopRecord::default();
        record.sent(Signalled::Ark {
            pid,
            start_ticks: 7,
        });
        record
    };
    let runs = |_: u32, _: u64| true;
    let gone = |_: u32, _: u64| false;
    assert_eq!(
        carried_outcome(&ok, Some(1), Some(2), &none, &runs),
        ("ready", None)
    );
    assert_eq!(
        carried_outcome(&ok, Some(1), Some(1), &none, &runs).0,
        "skipped"
    );
    assert_eq!(
        carried_outcome(&ok, Some(1), None, &none, &runs).0,
        "skipped"
    );
    // AH 2: an error with nothing signalled is refused, and only that.
    assert_eq!(
        carried_outcome(&err, Some(1), Some(1), &none, &runs),
        ("refused", Some("REFUSED: y".to_owned()))
    );
    // An error after a stop was sent is failed, naming the pid signalled and whether it
    // still runs.
    assert_eq!(
        carried_outcome(&err, Some(1), Some(1), &ark(1), &runs),
        (
            "failed",
            Some("REFUSED: y; ark pid 1 was signalled and still runs".to_owned())
        )
    );
    assert_eq!(
        carried_outcome(&err, Some(1), None, &ark(1), &gone),
        (
            "failed",
            Some("REFUSED: y; ark pid 1 was signalled and is gone".to_owned())
        )
    );
    // A different ark running now is failed, naming it, whether or not this one signalled.
    assert_eq!(
        carried_outcome(&err, Some(1), Some(2), &none, &runs),
        (
            "failed",
            Some("REFUSED: y; a different ark, pid 2, runs now".to_owned())
        )
    );
    assert_eq!(
        carried_outcome(&err, Some(1), Some(2), &ark(1), &gone),
        (
            "failed",
            Some(
                "REFUSED: y; ark pid 1 was signalled and is gone; a different ark, pid 2, \
                 runs now"
                    .to_owned()
            )
        )
    );
    // AM 2: a handover's SIGINT alone makes it failed, never "nothing was stopped".
    let mut interrupted = StopRecord::default();
    interrupted.sent(Signalled::PeerServe {
        pid: 9,
        start_ticks: 3,
    });
    assert_eq!(
        carried_outcome(&err, None, None, &interrupted, &runs),
        (
            "failed",
            Some(
                "REFUSED: y; epr peer serve pid 9 was interrupted (SIGINT) and still runs"
                    .to_owned()
            )
        )
    );
    // AL 4: the bound's own line already names the pid; it is not said twice.
    let bound: Outcome<ExitCode> =
        Err("ark pid 1 was signalled and still runs 610s after its stop; …".into());
    assert_eq!(
        carried_outcome(&bound, Some(1), Some(1), &ark(1), &runs),
        (
            "failed",
            Some("ark pid 1 was signalled and still runs 610s after its stop; …".to_owned())
        )
    );
}

/// Y step 1: the line refusing a carried restart whose head moved names both CIDs and the
/// ark that still runs; the judged head is no refusal.
#[test]
fn a_carried_restart_refuses_a_head_its_asker_did_not_judge() {
    assert_eq!(judged_head_refusal("bafy-a", "bafy-a", Some(7)), None);
    assert_eq!(
        judged_head_refusal("bafy-a", "bafy-b", Some(7)).unwrap(),
        "REFUSED: the device head is bafy-b, not bafy-a that this restart's asker judged; \
         nothing was stopped and ark pid 7 still runs; run `epr device supervise` to judge \
         it anew"
    );
    assert!(judged_head_refusal("bafy-a", "bafy-b", None)
        .unwrap()
        .contains("no ark runs"));
}

/// N: a non-ELF `ARK_BIN` is refused before anything is spawned, in one line; an ELF binary
/// is taken.
#[test]
fn a_non_elf_ark_bin_is_refused_before_any_spawn() {
    let dir = tempfile::tempdir().unwrap();
    let wrapper = script(dir.path(), "ark", "exec /bin/true");
    let refused = explicit_ark(wrapper.clone()).unwrap_err();
    assert_eq!(
        refused,
        format!(
            "REFUSED: ARK_BIN={} is not an ELF binary; a wrapper script cannot be proven to \
             be ark (its pid runs the interpreter), so name the ark binary itself",
            wrapper.display()
        )
    );
    let elf = dir.path().join("elf-ark");
    fs::copy("/bin/sh", &elf).unwrap();
    assert_eq!(explicit_ark(elf.clone()).unwrap(), elf);
    let missing = dir.path().join("missing");
    assert!(explicit_ark(missing)
        .unwrap_err()
        .contains("is not an executable file"));
}

/// N: an orphan is asked for again before every plain retry. A child an earlier ark left
/// running that is found only after the scope failed refuses the plain start.
#[test]
fn a_plain_retry_asks_again_for_an_orphan() {
    let fixture = fixture(RECORDING_ARK);
    let stand_in = tempfile::tempdir().unwrap();
    let mut orphan = Command::new("/bin/sleep").arg("30").spawn().unwrap();
    let (_, started_ms) = proc_started(orphan.id()).unwrap();
    let passport = serde_json::json!({
        "schema": 1,
        "kind": "runtime-passport",
        "manifest": "m",
        "node": null,
        "incarnation": 1,
        "ark_version": "0",
        "processes": [{
            "name": "peer",
            "artifact_sha256": "",
            "artifact_path": "",
            "pid": orphan.id(),
            "started_at_epoch_ms": started_ms,
            "ready": false,
            "effective_tier": "none",
            "deaths_in_window": 0,
        }],
        "last_verdict": null,
        "updated_at_epoch_ms": 0,
    });
    let prepared = stand_in.path().join("passport.json");
    fs::write(&prepared, passport.to_string()).unwrap();
    let ark_dir = fixture.data_root.join("ark");
    let scope = stand_in_scope(
        stand_in.path(),
        &format!(
            "mkdir -p {dir} && cp {prepared} {dir}/passport.json; exit 7",
            dir = ark_dir.display(),
            prepared = prepared.display()
        ),
    );
    let mut said = Vec::new();
    let refused = start_ark_in(
        &mut said,
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Ok(scope),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    );
    let _ = orphan.kill();
    let _ = orphan.wait();
    if let Ok(started) = &refused {
        let cgroup = ark_cgroup(&fixture.data_root);
        stop_and_see_gone(&fixture, started, &cgroup, false);
    }
    let refused = refused.unwrap_err();
    assert!(
        refused.contains(&format!("peer (pid {}) from an earlier ark", orphan.id())),
        "{refused}"
    );
    assert!(!fixture.data_root.join("supervise.json").exists());
}

/// AI 2, 5: a carry whose `systemd-run` does not answer by its deadline is refused, and the
/// unit it may have started is stopped first (`systemctl --user stop <unit>`, beside the
/// host's `systemd-run`); the refusal says whether that stop was confirmed and is written as
/// `refused`.
/// AK 4: for each kind of carried unit, the name its asker starts it under and writes in its
/// `carried` row ([`carry_unit_name`]) is the name the unit derives from the arguments the
/// real call site builds ([`unit_asker`], as both units' parsers read them). The deferral
/// waits for another pid than its asker's, which is where the two used to part.
#[test]
fn a_carried_unit_is_named_after_its_asker_on_both_sides() {
    let own_ticks = proc_stat(std::process::id()).map(|(_, ticks)| ticks);
    let asked = carry_unit_name(own_ticks).unwrap();
    let checkout = Path::new("/checkout");
    // The pid a deferral was told to restart after: this process's parent, not itself.
    let parent = proc_ppid(std::process::id()).unwrap();
    let parent_ticks = proc_stat(parent).unwrap().1;
    let kinds = [
        (
            "hand",
            hand_unit_args(Path::new("/data"), "bafyhead", "hand", false, own_ticks),
        ),
        (
            "landing",
            landing_unit_args(
                checkout,
                "follow",
                "epr",
                Some("bafyland"),
                "bafyhead",
                own_ticks,
            ),
        ),
        (
            "deferral",
            deferral_unit_args(
                checkout,
                "follow",
                "epr",
                Some("bafyland"),
                (parent, parent_ticks),
                own_ticks,
            ),
        ),
    ];
    for (kind, args) in kinds {
        let (pid, ticks) = unit_asker(|flag| arg_after(&args, flag)).unwrap();
        assert_eq!(
            restart_unit_name(pid, ticks),
            asked,
            "{kind}: the unit's own name is its asker's ({args:?})"
        );
    }
}

#[test]
fn a_carry_past_its_deadline_stops_its_unit_before_it_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = dir.path().join("runtime");
    fs::create_dir_all(runtime.join("systemd")).unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(runtime.join("systemd/private")).unwrap();
    let linger = dir.path().join("linger");
    fs::create_dir(&linger).unwrap();
    fs::write(linger.join("steward"), b"").unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let (begun, stopped) = (dir.path().join("begun"), dir.path().join("stopped"));
    crate::fork_test::write_executable(
        &bin.join("systemd-run"),
        &format!("#!/bin/sh\n: > {}\nexec sleep 60\n", begun.display()),
    );
    crate::fork_test::write_executable(
        &bin.join("systemctl"),
        &format!("#!/bin/sh\necho \"$@\" > {}\n", stopped.display()),
    );
    let host = Host {
        runtime_dir: runtime,
        linger_dir: linger,
        user: Some("steward".into()),
        uid: 4242,
        own_cgroup: Some("/user.slice/user-4242.slice/session-3.scope".into()),
        systemd_run_paths: vec![bin.join("systemd-run")],
    };
    let ticks = proc_stat(std::process::id()).map(|(_, ticks)| ticks);
    let unit = restart_unit_name(std::process::id(), ticks.unwrap());
    let data_root = dir.path().join("data");
    fs::create_dir(&data_root).unwrap();
    let carried = carry_unit(&host, ticks, &["device".into()], |unit| unit.to_owned());
    let refused = record_hand_carry(&data_root, "hand", carried.map(Some)).unwrap_err();
    assert!(begun.exists(), "the unit's systemd-run ran: {refused}");
    assert_eq!(
        fs::read_to_string(&stopped).unwrap_or_default().trim(),
        format!("--user stop {unit}.service"),
        "{refused}"
    );
    assert!(
        refused.contains(&format!(
            "unit {unit}.service may have started; systemctl --user stop {unit}.service \
             confirmed it stopped"
        )),
        "{refused}"
    );
    let row = receipt::newest(&data_root).unwrap();
    assert_eq!(row.outcome, "refused");
}

/// P: `--no-scope` starts plainly and runs no probe. On a host where the probe does run (it
/// leaves a mark), the declined plan leaves none.
#[test]
fn no_scope_runs_no_probe() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = dir.path().join("runtime");
    fs::create_dir_all(runtime.join("systemd")).unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(runtime.join("systemd/private")).unwrap();
    let linger = dir.path().join("linger");
    fs::create_dir(&linger).unwrap();
    fs::write(linger.join("steward"), b"").unwrap();
    let mark = dir.path().join("probed");
    let systemd_run = dir.path().join("systemd-run");
    crate::fork_test::write_executable(
        &systemd_run,
        &format!("#!/bin/sh\necho \"$@\" >> {}\n", mark.display()),
    );
    let host = Host {
        runtime_dir: runtime,
        linger_dir: linger,
        user: Some("steward".into()),
        uid: 4242,
        own_cgroup: Some("/user.slice/user-4242.slice/session-3.scope".into()),
        systemd_run_paths: vec![systemd_run],
    };
    let declined = plan_start(
        &host,
        dir.path(),
        Decline {
            enforcement: false,
            scope: true,
        },
    );
    assert_eq!(
        declined.scope.unwrap_err(),
        "the operator declined it with --no-scope"
    );
    assert!(!mark.exists(), "--no-scope ran the probe");
    let detected = plan_start(&host, dir.path(), Decline::default());
    assert!(detected.scope.is_ok());
    assert!(mark.exists(), "this host does run the probe");
}

/// M: a scoped `systemd-run` that cannot be spawned at all is a scope failure like any
/// other: one line, then the plain start.
#[test]
fn a_scoped_spawn_that_fails_is_followed_by_a_plain_start() {
    let fixture = fixture(RECORDING_ARK);
    let missing = fixture.data_root.join("no-such-dir/systemd-run");
    let scope = Scope {
        systemd_run: missing.clone(),
        args: vec![],
        runtime_dir: scope::runtime_dir_of(4242),
    };
    let mut said = Vec::new();
    let started = start_ark_in(
        &mut said,
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Ok(scope),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    assert!(!started.scoped);
    assert!(scope::runs_binary(started.pid, &fixture.ark));
    assert_eq!(
        String::from_utf8(said).unwrap(),
        format!(
            "device ark: ark runs without a cgroup of its own (systemd-run could not be \
             started: {}: No such file or directory (os error 2))\n",
            missing.display()
        )
    );
    let cgroup = ark_cgroup(&fixture.data_root);
    stop_and_see_gone(&fixture, &started, &cgroup, false);
}

/// A scope whose `systemd-run` never execs ark is stopped at [`scope::SCOPE_WAIT`] (it is our
/// own child), and ark then starts plainly.
#[test]
fn a_systemd_run_that_never_execs_ark_is_stopped_and_followed_by_a_plain_start() {
    let fixture = fixture(RECORDING_ARK);
    let stand_in = tempfile::tempdir().unwrap();
    // It stops itself: its exe stays the stand-in, it holds no child, it burns nothing.
    let scope = stand_in_scope(stand_in.path(), "kill -STOP $$");
    let mut said = Vec::new();
    let began = Instant::now();
    let started = start_ark_in(
        &mut said,
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Ok(scope.clone()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    assert!(began.elapsed() >= scope::SCOPE_WAIT);
    assert!(scope::runs_binary(started.pid, &fixture.ark));
    assert!(
        none_runs(&scope.systemd_run),
        "the stopped stand-in was killed"
    );
    let cgroup = ark_cgroup(&fixture.data_root);
    assert_eq!(cgroup, own_cgroup());
    assert_eq!(
        String::from_utf8(said).unwrap(),
        "device ark: ark runs without a cgroup of its own (systemd-run did not start ark \
         within 5s and was stopped)\n"
    );
    stop_and_see_gone(&fixture, &started, &cgroup, false);
}

/// Ark gets a full start watch from the moment the pid is ark, however long `systemd-run`
/// took: an ark that dies one second after a one-second `systemd-run` is refused (counted
/// from the spawn it would have read as up), and one that stays is recorded as the pid
/// `systemd-run` exec'd it in.
#[test]
fn ark_gets_its_own_full_start_watch_under_a_slow_scope() {
    let stand_in = tempfile::tempdir().unwrap();
    let slow = stand_in_scope(stand_in.path(), "sleep 1; exec \"$0\" \"$@\"");

    let dying = fixture("sleep 1; exit 3");
    let refused = start_ark_in(
        &mut Vec::new(),
        &dying.data_root,
        &dying.head,
        &dying.head_cid,
        &dying.ark,
        StartPlan {
            scope: Ok(slow.clone()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap_err();
    assert!(refused.contains("REFUSED: ark exited at once"), "{refused}");

    let staying = fixture(RECORDING_ARK);
    let began = Instant::now();
    let started = start_ark_in(
        &mut Vec::new(),
        &staying.data_root,
        &staying.head,
        &staying.head_cid,
        &staying.ark,
        StartPlan {
            scope: Ok(slow),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    assert!(began.elapsed() >= Duration::from_secs(1) + scope::START_WATCH);
    let read = |name: &str| fs::read_to_string(staying.data_root.join(name)).unwrap();
    assert_eq!(read("pid").trim(), started.pid.to_string());
    assert!(scope::runs_binary(started.pid, &staying.ark));
    let cgroup = ark_cgroup(&staying.data_root);
    stop_and_see_gone(&staying, &started, &cgroup, false);
}

/// A declared grace no clock can hold (u64::MAX ms) neither panics nor hangs the stop: the
/// clamp reads it at the stated maximum, a manifest file declaring it is refused on read (AQ),
/// and an ark that stops at once is stopped at once.
#[test]
fn a_huge_declared_grace_cannot_make_the_stop_panic_or_hang() {
    assert_eq!(stop_wait(u64::MAX), MAX_STOP_GRACE + STOP_MARGIN);
    assert_eq!(stop_wait(0), STOP_MARGIN);
    assert_eq!(stop_wait(1_500), Duration::from_millis(1_500) + STOP_MARGIN);
    // The handover wait takes the same clamp; an undeclared grace waits HANDOVER_WAIT.
    assert_eq!(handover_wait(u64::MAX), MAX_STOP_GRACE + STOP_MARGIN);
    assert_eq!(handover_wait(0), HANDOVER_WAIT);
    assert_eq!(
        handover_wait(1_500),
        Duration::from_millis(1_500) + STOP_MARGIN
    );

    let fixture = fixture(RECORDING_ARK);
    let mut head = RuntimeManifest {
        processes: vec![ark_core::ChildSpec {
            name: "child".into(),
            kind: ark_core::manifest::ProcessKind::Native,
            artifact: ArtifactRef::Pinned {
                cid: None,
                sha256: "0".repeat(64),
                bytes: None,
            },
            argv: vec!["{artifact}".into()],
            ..ark_core::ChildSpec::default()
        }],
        ..RuntimeManifest::default()
    };
    head.processes[0].policy.shutdown.grace_ms = u64::MAX;
    // A started stand-in ark (it exits on SIGTERM), then the huge grace in its manifest.
    let started = start_ark_in(
        &mut Vec::new(),
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Err("a test".into()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    fs::write(
        fixture.data_root.join("manifest.json"),
        declaration::render_manifest(&head).unwrap(),
    )
    .unwrap();
    let began = Instant::now();
    stop_ark(&fixture.data_root, &started, &mut StopRecord::default()).unwrap();
    assert!(began.elapsed() < Duration::from_secs(5));
}

/// Dropping a restart turn unlocks it even while a child forked by another thread is paused
/// before exec with its inherited descriptor copy.
#[cfg(unix)]
#[test]
fn a_restart_turn_ends_despite_a_forked_child() {
    let dir = tempfile::tempdir().unwrap();
    let turn = RestartTurn::take(dir.path()).unwrap();
    let (mut release, child) = park_child_before_exec();
    drop(turn);
    let reacquired = RestartTurn::take_within(dir.path(), Duration::ZERO);
    if let Err(error) = reacquired {
        panic!("{error}");
    }
    release.release();
    child.join();
}

#[test]
fn carry_watch_expiry_needs_one_conclusive_failure_on_the_bound_grant() {
    let args = ["{artifact}", "flow", "carry", "watch", "--grant", "bound"].map(String::from);
    let expired = GrantCheck {
        check: "grant has not expired",
        passed: false,
        basis: GrantCheckBasis::Content,
        voids: false,
        detail: String::new(),
    };
    assert_eq!(
        expired_watch_grant(&args, |cid| {
            assert_eq!(cid, "bound");
            Some(vec![expired.clone()])
        }),
        Some("bound")
    );
    let healthy = GrantCheck {
        passed: true,
        ..expired.clone()
    };
    let unreadable = GrantCheck {
        basis: GrantCheckBasis::Unreadable,
        ..expired.clone()
    };
    let revoked = GrantCheck {
        check: "no void names the Commitment",
        ..expired.clone()
    };
    for result in [
        None,
        Some(vec![healthy]),
        Some(vec![unreadable]),
        Some(vec![expired, revoked]),
    ] {
        assert_eq!(expired_watch_grant(&args, |_| result), None);
    }
    assert_eq!(expired_watch_grant(&args[..5], |_| unreachable!()), None);
    assert_eq!(expired_watch_grant(&args[1..], |_| unreachable!()), None);
}

#[test]
fn a_passport_present_but_unreadable_is_not_absent() {
    let root = tempfile::tempdir().unwrap();
    assert!(
        load_passport(root.path()).unwrap().is_none(),
        "none is absent"
    );
    assert!(live_orphan(root.path()).unwrap().is_none());
    fs::create_dir_all(root.path().join("ark")).unwrap();
    let path = root.path().join("ark/passport.json");
    fs::write(&path, b"{ not a passport").unwrap();
    let refused = load_passport(root.path()).unwrap_err();
    assert!(
        refused.starts_with(&format!(
            "REFUSED: {} is present but unreadable (",
            path.display()
        )),
        "{refused}"
    );
    assert!(
        !["remove", "delete", "rm "]
            .iter()
            .any(|word| refused.contains(word)),
        "the message never suggests deleting the passport: {refused}"
    );
    assert_eq!(live_orphan(root.path()).unwrap_err(), refused);
    // A passport that cannot be read at all (a directory in its place) is no absent one either.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(load_passport(root.path()).is_err());
}

/// S: the refusal names the file and the error and says whether an ark runs for this data
/// root; with none running it gives the way out, never deleting the file.
#[test]
fn an_unreadable_passport_is_refused_saying_whether_ark_runs() {
    let path = Path::new("/d/ark/passport.json");
    assert_eq!(
        unreadable_passport(path, "EOF", Some(42)),
        "REFUSED: /d/ark/passport.json is present but unreadable (EOF); ark pid 42 runs for \
         this data root and rewrites its passport itself, so it was left alone and nothing \
         was stopped"
    );
    assert_eq!(
        unreadable_passport(path, "EOF", None),
        "REFUSED: /d/ark/passport.json is present but unreadable (EOF); no ark runs for this \
         data root. Way out: check that no ark and none of its children run for this data \
         root, move the file aside and keep it (mv /d/ark/passport.json \
         /d/ark/passport.json.unreadable), then run `epr device supervise` again; the \
         incarnation count starts again"
    );
}

/// S: with a moved head and an unreadable passport, supervise refuses before the stop and
/// the running ark is left alone (this also pins read-before-stop); `--status` still says
/// what the record proves, then the passport error on its own line.
#[test]
fn an_unreadable_passport_leaves_a_running_ark_alone() {
    let fixture = fixture(RECORDING_ARK);
    let started = start_ark_in(
        &mut Vec::new(),
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Err("declined by the test".to_owned()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    fs::create_dir_all(fixture.data_root.join("ark")).unwrap();
    let path = fixture.data_root.join("ark/passport.json");
    fs::write(&path, b"{ not a passport").unwrap();
    let mut moved = fixture.head.clone();
    moved.processes[0].name = "moved".into();
    let held = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let refused = supervise(
            &fixture.data_root,
            None,
            &moved,
            None,
            false,
            None,
            "hand",
            &mut StopRecord::default(),
            &mut Act::default(),
        )
        .unwrap_err();
        assert!(
            refused.contains(&format!("ark pid {} runs for this data root", started.pid)),
            "{refused}"
        );
        assert!(
            running(&fixture.data_root).unwrap().is_some(),
            "ark was stopped"
        );
        assert!(!fixture.data_root.join("stopped").exists());
        let status = read_status(&fixture.data_root, &moved).unwrap();
        let text = status_text(&status);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(
            lines[0],
            format!(
                "device ark: running pid {} (proven ark), not scoped, started with \
                 enforcement on and the scope by detection",
                started.pid
            )
        );
        assert!(lines[1].starts_with("device ark: REFUSED: "), "{text}");
        assert_eq!(lines.len(), 2, "{text}");
    }));
    stop_ark(&fixture.data_root, &started, &mut StopRecord::default()).unwrap();
    if let Err(panic) = held {
        std::panic::resume_unwind(panic);
    }
}

/// T: an ark started through a symlink is still this ark after the symlink is retargeted:
/// `running()` finds it and a stop ends it. The proof is what `/proc/<pid>/exe` read at start.
#[test]
fn an_ark_started_through_a_symlink_stays_this_ark_after_a_retarget() {
    let fixture = fixture(RECORDING_ARK);
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("ark");
    std::os::unix::fs::symlink(&fixture.ark, &link).unwrap();
    let started = start_ark_in(
        &mut Vec::new(),
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &link,
        StartPlan {
            scope: Err("declined by the test".to_owned()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    let other = links.path().join("other");
    fs::copy("/bin/true", &other).unwrap();
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&other, &link).unwrap();
    let held = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let found = running(&fixture.data_root).unwrap();
        assert_eq!(
            found.map(|s| s.pid),
            Some(started.pid),
            "no longer this ark"
        );
    }));
    if let Err(panic) = held {
        // Not this ark by the old rule: end the stand-in by its own pid, which this test
        // started, then fail.
        let _ = Command::new("kill").arg(started.pid.to_string()).status();
        std::panic::resume_unwind(panic);
    }
    // AD 4: a restart through the retargeted link stops the ark started before the retarget
    // and starts the new target, which is then this ark.
    let newer = links.path().join("newer-ark");
    fs::copy(&fixture.ark, &newer).unwrap();
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&newer, &link).unwrap();
    let restarted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        stop_and_see_gone(&fixture, &started, &own_cgroup(), false);
        fs::remove_file(fixture.data_root.join("stopped")).unwrap();
        let again = start_ark_in(
            &mut Vec::new(),
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &link,
            StartPlan {
                scope: Err("declined by the test".to_owned()),
                decline: Decline::default(),
                marks: Marks::default(),
            },
            false,
        )
        .unwrap();
        assert_ne!(again.pid, started.pid);
        assert_eq!(again.exe, Some(fs::canonicalize(&newer).unwrap()));
        assert_eq!(
            running(&fixture.data_root).unwrap().map(|s| s.pid),
            Some(again.pid)
        );
        stop_and_see_gone(&fixture, &again, &own_cgroup(), false);
    }));
    if let Err(panic) = restarted {
        // End any stand-in this test started, by its own pid, then fail.
        let _ = Command::new("kill").arg(started.pid.to_string()).status();
        if let Ok(text) = fs::read_to_string(fixture.data_root.join("pid")) {
            let _ = Command::new("kill").arg(text.trim()).status();
        }
        std::panic::resume_unwind(panic);
    }
}

/// A stand-in ark with one child of its own (`sleep`), whose pid it records in `child`.
const PARENT_ARK: &str = "sleep 300 &\n\
     echo \"$!\" > \"$PWD/child\"\n\
     trap 'kill $!; exit 0' TERM\n\
     while :; do sleep 0.1; done";

/// `ark/passport.json` with one row per `(name, pid, ready, started_at_epoch_ms)`.
fn write_passport_rows(data_root: &Path, rows: &[(&str, Option<u32>, bool, u64)]) {
    let processes: Vec<_> = rows
        .iter()
        .map(|(name, pid, ready, at)| {
            serde_json::json!({
                "name": name, "artifact_sha256": "0".repeat(64), "artifact_path": "/x",
                "pid": pid, "started_at_epoch_ms": pid.map(|_| *at), "ready": ready,
                "effective_tier": "none", "deaths_in_window": 0,
            })
        })
        .collect();
    fs::create_dir_all(data_root.join("ark")).unwrap();
    fs::write(
        data_root.join("ark/passport.json"),
        serde_json::to_vec(&serde_json::json!({
            "schema": 1, "kind": "runtime-passport", "manifest": "m", "node": null,
            "incarnation": 1, "ark_version": "t", "processes": processes,
            "last_verdict": null, "updated_at_epoch_ms": 0,
        }))
        .unwrap(),
    )
    .unwrap();
}

/// AW: a hand restart (`only: None`) waits for the children ark is expected to keep running,
/// the permanent ones. A transient child that has exited cleanly (no pid) is not waited for,
/// so a healthy device ends `ready` with the true seconds; a permanent child that never
/// becomes ready still ends `not-ready`. The first-spawn wait is spent before either call, so
/// a child that is waited for and absent would be overdue at once.
#[test]
fn a_hand_restart_waits_only_for_the_children_ark_keeps_running() {
    let fixture = fixture(PARENT_ARK);
    let mut started = start_ark_in(
        &mut Vec::new(),
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Err("declined by the test".to_owned()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        started.started_at_epoch_ms = 0;
        let deadline = Instant::now() + Duration::from_secs(10);
        let child: u32 = loop {
            if let Some(pid) = fs::read_to_string(fixture.data_root.join("child"))
                .ok()
                .and_then(|text| text.trim().parse().ok())
            {
                break pid;
            }
            assert!(Instant::now() < deadline, "the stand-in never spawned");
            thread::sleep(Duration::from_millis(50));
        };
        let mut head = fixture.head.clone();
        head.processes[0].name = "keeper".into();
        head.processes[0].readiness = vec![ark_core::Probe::ExecutableIdentity { patience_ms: 0 }];
        let mut once = head.processes[0].clone();
        once.name = "once".into();
        once.policy.restart = ark_core::manifest::Restart::Transient;
        head.processes.push(once);

        write_passport_rows(
            &fixture.data_root,
            &[
                ("keeper", Some(child), true, epoch_ms()),
                ("once", None, false, 0),
            ],
        );
        let took = wait_children(&fixture.data_root, &head, &started, Awaited::Permanent)
            .unwrap_or_else(|(_, why)| panic!("{why}"));
        assert!(took < Duration::from_secs(5), "{took:?}");

        write_passport_rows(
            &fixture.data_root,
            &[("keeper", Some(child), false, 0), ("once", None, false, 0)],
        );
        let (_, why) =
            wait_children(&fixture.data_root, &head, &started, Awaited::Permanent).unwrap_err();
        assert!(
            why.starts_with("not ready: keeper (readiness budget") && !why.contains("once"),
            "{why}"
        );

        // A release judged long after its start: a child in restart backoff has no pid at that
        // moment, and gets the first-spawn wait from there.
        write_passport_rows(&fixture.data_root, &[("keeper", None, false, 0)]);
        let data_root = fixture.data_root.clone();
        let respawned = thread::spawn(move || {
            thread::sleep(Duration::from_secs(1));
            write_passport_rows(&data_root, &[("keeper", Some(child), true, epoch_ms())]);
        });
        let named = ["keeper".to_owned()];
        let late = wait_children(&fixture.data_root, &head, &started, Awaited::Named(&named));
        respawned.join().unwrap();
        late.unwrap_or_else(|(_, why)| panic!("{why}"));
    }));
    let _ = Command::new("kill").arg(started.pid.to_string()).status();
    if let Ok(text) = fs::read_to_string(fixture.data_root.join("child")) {
        let _ = Command::new("kill").arg(text.trim()).status();
    }
    if let Err(panic) = checked {
        std::panic::resume_unwind(panic);
    }
}

/// A release that ends between the last look at it and the verdict did not pass: the ark before
/// it starts again. The turn is held here from before the wait until the ark has ended, so the
/// verdict is always the late one.
#[test]
fn a_release_that_ends_before_its_verdict_is_written_gives_way() {
    let fixture = fixture(PARENT_ARK);
    let mut started = start_ark_in(
        &mut Vec::new(),
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Err("declined by the test".to_owned()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    let mut pids = vec![started.pid.to_string()];
    let child_of = |not: Option<u32>| -> u32 {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let read = fs::read_to_string(fixture.data_root.join("child")).unwrap_or_default();
            match read.trim().parse() {
                Ok(pid) if Some(pid) != not => break pid,
                _ => assert!(Instant::now() < deadline, "the stand-in never spawned"),
            }
            thread::sleep(Duration::from_millis(50));
        }
    };
    let child = child_of(None);
    pids.push(child.to_string());
    let name = fixture.head.processes[0].name.clone();
    write_passport_rows(
        &fixture.data_root,
        &[(name.as_str(), Some(child), true, epoch_ms())],
    );
    started.trial = Some(Trial {
        release: "next".into(),
        before: fixture.ark.clone(),
        judged: vec![name],
        began_at_epoch_ms: started.started_at_epoch_ms,
        failed: None,
    });
    write_record(&fixture.data_root, &started).unwrap();

    let turn = RestartTurn::take(&fixture.data_root).unwrap();
    let concluded = thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            conclude(
                &mut Vec::new(),
                &fixture.data_root,
                &fixture.head,
                &fixture.head_cid,
                Brought::plain(started.clone()),
            )
        });
        // The child is ready, so the wait ends at once and only the turn is waited for.
        thread::sleep(Duration::from_secs(2));
        let _ = Command::new("kill").args(["-9", &pids[0]]).status();
        while is_same_process(started.pid, started.start_ticks) {
            thread::sleep(Duration::from_millis(20));
        }
        drop(turn);
        waiting.join().unwrap()
    });
    if let Ok(brought) = &concluded {
        if brought.started.pid != started.pid {
            pids.push(brought.started.pid.to_string());
            pids.push(child_of(Some(child)).to_string());
        }
    }
    for pid in &pids {
        let _ = Command::new("kill").args(["-9", pid]).status();
    }
    let brought = concluded.unwrap();
    assert_eq!(
        brought.fell_back.map(|fell| (fell.release, fell.why)),
        Some(("next".to_owned(), "ark exited".to_owned()))
    );
    assert_ne!(brought.started.pid, started.pid, "the ark before it runs");
}

/// T: `--data-root` is absolute from parse on, a relative one resolved against the working
/// directory.
#[test]
fn a_relative_data_root_is_made_absolute_at_parse() {
    let here = std::env::current_dir().unwrap();
    assert_eq!(data_root_arg("no-such-root/x"), here.join("no-such-root/x"));
    let root = tempfile::tempdir().unwrap();
    let canonical = fs::canonicalize(root.path()).unwrap();
    assert_eq!(data_root_arg(&root.path().to_string_lossy()), canonical);
    assert!(data_root_arg(".").is_absolute());
}

/// U: a landing restart ignores an `ARK_BIN` it inherited, from under ark or not, resolves ark
/// as if it were unset and says so in one line: taken, it would restart the ark that runs and set
/// the landed release aside. A hand supervise from a child with `ARK_BIN` set is still refused.
#[test]
fn a_landing_restart_ignores_an_inherited_ark_bin_and_says_so() {
    let data_root = tempfile::tempdir().unwrap();
    let ark = |name: &str| {
        let path = data_root.path().join(name);
        fs::copy("/bin/sh", &path).unwrap();
        path
    };
    let (recorded, named, released) = (ark("recorded-ark"), ark("named-ark"), ark("released"));
    let started = Started {
        pid: 100,
        ark: recorded.clone(),
        ..Started::default()
    };
    write_record(data_root.path(), &started).unwrap();
    let choose = |release| {
        let inherited = Some(named.clone().into_os_string());
        landing_ark(data_root.path(), inherited, Ok(release)).unwrap()
    };
    let (chosen, said) = choose(None);
    assert_eq!(chosen.path, recorded);
    assert_eq!(
        said.as_deref(),
        Some(
            format!(
                "device ark: ARK_BIN={} ignored: only `epr device supervise` run by hand names an \
                 ark, a landing restart does not; ark is {} (recorded in supervise.json)",
                named.display(),
                recorded.display()
            )
            .as_str()
        )
    );
    let (chosen, _) = choose(Some(("new".to_owned(), released.clone())));
    assert_eq!(chosen.path, released);
    // The hand path is unchanged: a child naming ARK_BIN is refused.
    let below = proc_tree(&[("self", "/s", 100), ("100", "/s", 1)]);
    assert!(
        refuse_from_under_ark(below.path(), &started, Decline::default(), true, false).is_err()
    );
}

/// V: where `pidfd_open` fails with ENOSYS or EPERM, the stop runs the same proofs, signals
/// by pid and says so once; a record naming another process is still refused unsignalled.
/// A stand-in ark that, on its first SIGTERM, takes `SLOW_STOP_S` seconds to go (past the
/// estimate a zero grace gives, [`STOP_MARGIN`]); a later one stops at once.
const SLOW_STOP_S: u64 = 13;

fn slow_stop_ark() -> String {
    format!(
        "echo \"$$\" > \"$PWD/pid\"\n\
         if [ -e \"$PWD/slow-done\" ]; then trap 'exit 0' TERM; else \
         trap ': > \"$PWD/slow-done\"; sleep {SLOW_STOP_S}; exit 0' TERM; fi\n\
         while :; do sleep 0.1; done"
    )
}

fn start_stand_in(fixture: &Fixture) -> Started {
    start_ark_in(
        &mut Vec::new(),
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Err("declined by the test".to_owned()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap()
}

/// The head written as `<data root>/manifest.json` with every grace set to `grace_ms`, as a
/// child of the same uid could rewrite it.
fn write_manifest_grace(fixture: &Fixture, grace_ms: u64) {
    let mut head = fixture.head.clone();
    for process in &mut head.processes {
        process.policy.shutdown.grace_ms = grace_ms;
    }
    fs::write(
        fixture.data_root.join("manifest.json"),
        serde_json::to_string(&head).unwrap(),
    )
    .unwrap();
}

/// AL 3, 6, AP 2: an ark that outlives the old estimate and then exits is waited out, with a
/// still-waiting line naming its pid and the seconds so far, and the stop it sent is
/// returned. The manifest says `grace_ms: 0` (an estimate of 10 s), and the stop is still
/// waited out past it. This proves the wait only: the new ark's start and the row a carried
/// unit writes after it are the integration test
/// `a_hand_supervise_from_a_grandchild_of_ark_is_carried_and_a_new_ark_comes_up`, and the
/// bound production hands down is
/// `the_production_stop_waits_to_the_hard_bound_whatever_the_manifest_says`.
#[test]
fn a_stop_past_its_estimate_is_waited_out_saying_so() {
    let fixture = fixture(&slow_stop_ark());
    let old = start_stand_in(&fixture);
    // After the start, as a child of the same uid could: ark keeps the grace it read.
    write_manifest_grace(&fixture, 0);
    let estimate = fs::read_to_string(fixture.data_root.join("manifest.json"))
        .ok()
        .and_then(|text| RuntimeManifest::from_json(&text).ok())
        .map(|m| stop_wait(longest_grace(&m)));
    assert_eq!(
        estimate,
        Some(STOP_MARGIN),
        "the rewritten manifest reads as grace 0"
    );
    let mut said = Vec::new();
    let mut stopped = StopRecord::default();
    let begun = Instant::now();
    let result = stop_ark_by(
        &fixture.data_root,
        &old,
        open_pidfd,
        &mut |l| said.push(l.to_owned()),
        STOP_BOUND,
        &mut stopped,
    );
    if result.is_err() {
        let _ = Command::new("kill")
            .args(["-KILL", &old.pid.to_string()])
            .status();
    }
    assert_eq!(result, Ok(()), "{said:?}");
    assert!(
        begun.elapsed() > STOP_MARGIN,
        "the stop outlived the old estimate"
    );
    let still = said
        .iter()
        .find(|l| l.contains("still waiting"))
        .unwrap_or_else(|| panic!("a still-waiting line: {said:?}"));
    assert!(
        still.contains(&format!("ark pid {} to stop, 1", old.pid)) && still.contains("s so far"),
        "{still}"
    );
    assert_eq!(
        stopped,
        StopRecord(vec![Signalled::Ark {
            pid: old.pid,
            start_ticks: old.start_ticks
        }])
    );
}

/// AQ, AV: epr's grace bound is ark core's constant. A `manifest.json` declaring one
/// millisecond more is still read where `stop_ark_by` reads it (never refused there), and
/// its estimate is the bound; refusing it is a separate check ([`preflight`]), which runs
/// before anything is stopped and names the cure.
#[test]
fn the_stop_grace_bound_is_arks_and_a_longer_grace_is_estimated_at_the_bound() {
    assert_eq!(
        MAX_STOP_GRACE,
        Duration::from_millis(ark_core::manifest::MAX_SHUTDOWN_GRACE_MS)
    );
    assert_eq!(STOP_BOUND, MAX_STOP_GRACE + STOP_MARGIN);
    let fixture = fixture(RECORDING_ARK);
    write_manifest_grace(&fixture, ark_core::manifest::MAX_SHUTDOWN_GRACE_MS);
    assert_eq!(stop_estimate(&fixture.data_root), STOP_BOUND);
    write_manifest_grace(&fixture, ark_core::manifest::MAX_SHUTDOWN_GRACE_MS + 1);
    let text = fs::read_to_string(fixture.data_root.join("manifest.json")).unwrap();
    assert!(RuntimeManifest::from_json(&text).is_ok());
    assert_eq!(stop_estimate(&fixture.data_root), STOP_BOUND);
    write_manifest_grace(&fixture, 0);
    assert_eq!(stop_estimate(&fixture.data_root), STOP_MARGIN);
    let mut head = fixture.head.clone();
    head.processes[0].policy.shutdown.grace_ms = ark_core::manifest::MAX_SHUTDOWN_GRACE_MS + 1;
    let refused = preflight(&head).unwrap_err();
    assert!(
        refused.contains(&format!("process {} declares", head.processes[0].name))
            && refused.contains("600001")
            && refused.contains("600000 ms")
            && refused.contains("`epr device apply --base <manifest.json>`"),
        "{refused}"
    );
}

/// AP 1: the wait production hands down is [`STOP_BOUND`], whatever `manifest.json` says.
/// Beside a manifest of `grace_ms: 0` (an estimate of [`STOP_MARGIN`]), an ark that takes
/// [`SLOW_STOP_S`] s to go is waited out by [`stop_ark`] itself, the call every restart path
/// makes; a bound taken from that file would give up at the estimate.
#[test]
fn the_production_stop_waits_to_the_hard_bound_whatever_the_manifest_says() {
    let fixture = fixture(&slow_stop_ark());
    let old = start_stand_in(&fixture);
    write_manifest_grace(&fixture, 0);
    let mut stopped = StopRecord::default();
    let result = stop_ark(&fixture.data_root, &old, &mut stopped);
    if result.is_err() {
        let _ = Command::new("kill")
            .args(["-KILL", &old.pid.to_string()])
            .status();
    }
    assert_eq!(result, Ok(()), "stop_ark gave up before its ark was gone");
    assert!(!is_same_process(old.pid, old.start_ticks));
    assert_eq!(
        stopped,
        StopRecord(vec![Signalled::Ark {
            pid: old.pid,
            start_ticks: old.start_ticks
        }])
    );
}

/// AL 4, 6: at the hard bound (injected here, so the test takes seconds) the stop is
/// `failed`, never a refusal: the line names the pid signalled and that it still runs.
#[test]
fn a_stop_past_the_hard_bound_fails_naming_the_pid_that_still_runs() {
    let fixture = fixture("echo \"$$\" > \"$PWD/pid\"\ntrap '' TERM\nwhile :; do sleep 0.1; done");
    let started = start_stand_in(&fixture);
    let mut stopped = StopRecord::default();
    let result = stop_ark_by(
        &fixture.data_root,
        &started,
        open_pidfd,
        &mut |_| {},
        Duration::from_secs(2),
        &mut stopped,
    );
    let alive = is_same_process(started.pid, started.start_ticks);
    let _ = Command::new("kill")
        .args(["-KILL", &started.pid.to_string()])
        .status();
    let error = result.unwrap_err();
    assert!(alive, "nothing escalated past SIGTERM");
    assert!(!error.starts_with("REFUSED"), "{error}");
    assert!(
        error.starts_with(&format!(
            "ark pid {} was signalled and still runs 2s after its stop",
            started.pid
        )),
        "{error}"
    );
    assert!(
        error.contains("epr device supervise"),
        "the cure stays: {error}"
    );
    let err: Outcome<ExitCode> = Err(error.clone());
    assert_eq!(
        carried_outcome(
            &err,
            Some(started.pid),
            Some(started.pid),
            &stopped,
            &|_, _| true
        ),
        ("failed", Some(error))
    );
}

/// AR: a stop that reaches the bound (injected, so this takes seconds) leaves the old ark
/// running, and `supervise_recorded` still writes `failed` naming the pid signalled, that it
/// still runs and the cure, on the arrival trigger and for a carried unit (which hands in its
/// turn), whatever `after` reads. A plain in-line hand supervise still writes no row
/// (recorded, not built). The head declares no process, so the stop is the whole call.
#[test]
fn a_stop_past_the_bound_is_failed_on_every_recorded_trigger() {
    for (trigger, carried, recorded) in [
        ("arrival", false, true),
        ("hand", true, true),
        ("hand", false, false),
    ] {
        let fixture =
            fixture("echo \"$$\" > \"$PWD/pid\"\ntrap '' TERM\nwhile :; do sleep 0.1; done");
        let started = start_stand_in(&fixture);
        let head = RuntimeManifest::default();
        let held = carried.then(|| RestartTurn::take(&fixture.data_root).unwrap());
        let mut stopped = StopRecord::default();
        let result = with_stop_bound(Duration::from_secs(2), || {
            supervise_recorded(
                &fixture.data_root,
                None,
                &head,
                None,
                false,
                None,
                trigger,
                held,
                &mut stopped,
            )
        });
        let alive = is_same_process(started.pid, started.start_ticks);
        let _ = Command::new("kill")
            .args(["-KILL", &started.pid.to_string()])
            .status();
        let error = result.unwrap_err();
        assert!(alive, "{trigger}/{carried}: nothing escalated past SIGTERM");
        assert_eq!(
            stopped,
            StopRecord(vec![Signalled::Ark {
                pid: started.pid,
                start_ticks: started.start_ticks
            }])
        );
        let row = receipt::newest(&fixture.data_root);
        if !recorded {
            assert!(row.is_none(), "an in-line hand writes no row: {row:?}");
            continue;
        }
        let row = row.unwrap_or_else(|| panic!("{trigger}/{carried}: no row; {error}"));
        assert_eq!(
            (row.trigger.as_str(), row.outcome.as_str()),
            (trigger, "failed")
        );
        let reason = row.reason.unwrap_or_default();
        assert!(
            reason.contains(&format!(
                "ark pid {} was signalled and still runs",
                started.pid
            )) && reason.contains("epr device supervise"),
            "{reason}"
        );
    }
}

/// AX 1: a stop that reaches the bound while a different ark has started (a landing that
/// took the device in that window) writes `failed` naming the pid signalled, that it still
/// runs, and that a different ark, with its pid, runs now, as a carried unit's outcome says.
/// The first stand-in marks that it was signalled; the test then starts the second, which
/// is recorded as the device's ark.
#[test]
fn a_stop_past_the_bound_says_a_different_ark_runs_now() {
    let fixture = fixture(
        "echo \"$$\" > \"$PWD/pid\"\ntrap 'touch \"$PWD/termed\"' TERM\nwhile :; do sleep 0.1; done",
    );
    let first = start_stand_in(&fixture);
    let head = RuntimeManifest::default();
    let mut stopped = StopRecord::default();
    let second = std::sync::Mutex::new(None::<Started>);
    let result = thread::scope(|scope| {
        scope.spawn(|| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !fixture.data_root.join("termed").exists() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
            *second.lock().unwrap() = Some(start_stand_in(&fixture));
        });
        with_stop_bound(Duration::from_secs(3), || {
            supervise_recorded(
                &fixture.data_root,
                None,
                &head,
                None,
                false,
                None,
                "arrival",
                None,
                &mut stopped,
            )
        })
    });
    let second = second.into_inner().unwrap();
    for pid in std::iter::once(first.pid).chain(second.as_ref().map(|s| s.pid)) {
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
    }
    let second = second.expect("the second stand-in never started");
    let error = result.unwrap_err();
    let row = receipt::newest(&fixture.data_root).unwrap_or_else(|| panic!("no row; {error}"));
    assert_eq!(
        (row.trigger.as_str(), row.outcome.as_str()),
        ("arrival", "failed")
    );
    let reason = row.reason.unwrap_or_default();
    assert!(
        reason.contains(&format!(
            "ark pid {} was signalled and still runs",
            first.pid
        )) && reason.contains(&format!("a different ark, pid {}, runs now", second.pid)),
        "{reason}"
    );
}

/// AM 3: the SIGTERM `stop_ark_by` sends to a real stand-in is in the record it returns.
#[test]
fn a_stop_returns_the_signal_it_sent() {
    let fixture = fixture(RECORDING_ARK);
    let started = start_stand_in(&fixture);
    let mut stopped = StopRecord::default();
    stop_ark_by(
        &fixture.data_root,
        &started,
        open_pidfd,
        &mut |_| {},
        STOP_BOUND,
        &mut stopped,
    )
    .unwrap();
    assert_eq!(
        stopped,
        StopRecord(vec![Signalled::Ark {
            pid: started.pid,
            start_ticks: started.start_ticks
        }])
    );
}

/// AM 3: the handover's SIGINT to a real stand-in daemon is in the record, with its pid.
#[test]
fn a_handover_returns_the_interrupt_it_sent() {
    fn released() -> Result<(PathBuf, bool), String> {
        Ok((PathBuf::from("/nonexistent/serve.lock"), false))
    }
    let mut daemon = Command::new("/bin/sleep").arg("60").spawn().unwrap();
    let pid = daemon.id();
    let start_ticks = proc_stat(pid).unwrap().1;
    let holder = Holder {
        pid,
        start_ticks,
        lock: PathBuf::from("/nonexistent/serve.lock"),
        wait: Duration::from_secs(2),
        ark: None,
    };
    let mut stopped = StopRecord::default();
    let result = hand_over_by(&holder, released, &mut stopped);
    let status = daemon.wait().unwrap();
    assert_eq!(result, Ok(()));
    assert_eq!(
        std::os::unix::process::ExitStatusExt::signal(&status),
        Some(libc::SIGINT),
        "{status}"
    );
    assert_eq!(
        stopped,
        StopRecord(vec![Signalled::PeerServe { pid, start_ticks }])
    );
}

#[test]
fn a_stop_without_a_pidfd_proves_the_same_and_signals_by_pid() {
    fn no_pidfd(_: libc::pid_t) -> std::io::Result<std::os::fd::OwnedFd> {
        Err(std::io::Error::from_raw_os_error(libc::ENOSYS))
    }
    fn not_permitted(_: libc::pid_t) -> std::io::Result<std::os::fd::OwnedFd> {
        Err(std::io::Error::from_raw_os_error(libc::EPERM))
    }
    let fixture = fixture(RECORDING_ARK);
    let started = start_ark_in(
        &mut Vec::new(),
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Err("declined by the test".to_owned()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    // A record naming another binary is refused with no pidfd too, and nothing is signalled.
    let elsewhere = fixture.data_root.join("other-ark");
    fs::copy("/bin/sh", &elsewhere).unwrap();
    let mislabelled = Started {
        ark: elsewhere.clone(),
        exe: Some(elsewhere),
        ..started.clone()
    };
    let mut said = Vec::new();
    let mut refused_record = StopRecord::default();
    let refused = stop_ark_by(
        &fixture.data_root,
        &mislabelled,
        not_permitted,
        &mut |l| said.push(l.to_owned()),
        STOP_BOUND,
        &mut refused_record,
    );
    assert!(refused_record.is_empty(), "nothing was signalled");
    let mut stopped_said = Vec::new();
    let stopped = stop_ark_by(
        &fixture.data_root,
        &started,
        no_pidfd,
        &mut |l| stopped_said.push(l.to_owned()),
        STOP_BOUND,
        &mut StopRecord::default(),
    );
    if stopped.is_err() {
        let _ = Command::new("kill").arg(started.pid.to_string()).status();
    }
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.contains("nothing was signalled")),
        "{refused:?}"
    );
    assert!(said.is_empty(), "{said:?}");
    stopped.unwrap();
    assert!(
        fixture.data_root.join("stopped").exists(),
        "no SIGTERM reached the ark"
    );
    assert_eq!(
        stopped_said,
        [format!(
            "device ark: no pidfd could be had for ark pid {} ({}); the stop signal went \
             by pid, after the same proofs (start tick, executable, arguments)",
            started.pid,
            std::io::Error::from_raw_os_error(libc::ENOSYS)
        )]
    );
}

/// W1: inside an outer container `.scope`, ark's own scope is the innermost `.scope`
/// ancestor of its cgroup; a process elsewhere in the container is not under ark.
#[test]
fn an_outer_container_scope_is_not_arks_own() {
    let ark = Started {
        pid: 100,
        scoped: true,
        ..Started::default()
    };
    let arks = "/box.scope/app.slice/run-p100-i1.scope/ark-x-supervisor";
    let beside = proc_tree(&[
        ("self", "/box.scope/app.slice/other.service", 1),
        ("100", arks, 1),
    ]);
    assert_eq!(ark_above(beside.path(), &ark), None);
    let within = proc_tree(&[
        (
            "self",
            "/box.scope/app.slice/run-p100-i1.scope/ark-x-child-a",
            1,
        ),
        ("100", arks, 1),
    ]);
    assert_eq!(ark_above(within.path(), &ark), Some(100));
}

/// AD 7: the deferred worker's output lands in the data root beside ark.log, both streams;
/// with no data root it goes nowhere.
#[test]
fn the_deferred_workers_output_lands_beside_ark_log() {
    let root = tempfile::tempdir().unwrap();
    let (out, err) = worker_output(Some(root.path().to_owned()));
    let status = Command::new("/bin/sh")
        .args(["-c", "echo said; echo failed >&2"])
        .stdout(out)
        .stderr(err)
        .status()
        .unwrap();
    assert!(status.success());
    let log = fs::read_to_string(root.path().join(WORKER_LOG)).unwrap();
    assert!(log.contains("said") && log.contains("failed"), "{log}");
    let (out, _) = worker_output(None);
    drop(out);
}

/// AD 5: an ark that exits between its start and its record is refused through
/// `start_ark_in` itself, never recorded, and reaped: no zombie is left behind.
#[test]
fn a_zombie_is_not_recorded_as_a_started_ark() {
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
    static PID: AtomicU32 = AtomicU32::new(0);
    static TICKS: AtomicU64 = AtomicU64::new(0);
    /// Ends the stand-in and waits until it is a zombie, then reads it as a start would.
    fn exits_first(pid: u32) -> Outcome<u64> {
        PID.store(pid, Ordering::SeqCst);
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
        let deadline = Instant::now() + Duration::from_secs(10);
        while proc_stat(pid).map(|(state, _)| state) != Some('Z') {
            assert!(Instant::now() < deadline, "pid {pid} never became a zombie");
            thread::sleep(Duration::from_millis(10));
        }
        TICKS.store(proc_stat(pid).map_or(0, |(_, t)| t), Ordering::SeqCst);
        recordable_ticks(pid)
    }
    let fixture = fixture(RECORDING_ARK);
    let refused = start_ark_by(
        &mut Vec::new(),
        &fixture.data_root,
        (&fixture.head, &fixture.head_cid),
        &fixture.ark,
        StartPlan {
            scope: Err("declined by the test".to_owned()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
        exits_first,
    )
    .unwrap()
    .unwrap_err();
    let pid = PID.load(Ordering::SeqCst);
    assert_eq!(
        refused,
        format!("ark pid {pid} exited before it could be recorded")
    );
    assert!(!fixture.data_root.join("supervise.json").exists());
    let ticks = TICKS.load(Ordering::SeqCst);
    assert_ne!(ticks, 0);
    assert_ne!(
        proc_stat(pid).map(|(_, t)| t),
        Some(ticks),
        "pid {pid} was left a zombie"
    );
    assert!(recordable_ticks(std::process::id()).is_ok());
}

#[test]
fn proc_stat_reads_this_process_and_survives_a_spaced_name() {
    let (state, ticks) = proc_stat(std::process::id()).unwrap();
    assert_ne!(state, 'Z');
    assert!(is_same_process(std::process::id(), ticks));
    assert!(!is_same_process(std::process::id(), ticks + 1));
    assert!(proc_started(std::process::id()).unwrap().1 <= epoch_ms());
}

#[test]
fn a_worktree_resolves_to_its_main_checkout_and_a_plain_root_to_itself() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main");
    let wt_git = main.join(".git/worktrees/wt");
    fs::create_dir_all(&wt_git).unwrap();
    fs::write(wt_git.join("commondir"), "../..\n").unwrap();
    let wt = dir.path().join("wt");
    fs::create_dir_all(&wt).unwrap();
    fs::write(wt.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();
    let main = fs::canonicalize(&main).unwrap();
    assert_eq!(main_checkout(&wt), main);
    assert_eq!(default_data_root(&wt), main.join(DATA_REL));
    assert_eq!(main_checkout(&main), main);
}

#[test]
fn an_unreadable_passport_refuses_to_reset_the_incarnation() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(carried_incarnation(dir.path()).unwrap(), 0);
    fs::create_dir_all(dir.path().join("ark")).unwrap();
    fs::write(dir.path().join("ark/passport.json"), "{").unwrap();
    assert!(carried_incarnation(dir.path())
        .unwrap_err()
        .contains("incarnation"));
}

#[test]
fn the_recorded_ark_is_reused_only_while_it_is_executable() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    assert!(recorded_ark(dir.path(), false).is_none(), "no record");
    let ark = dir.path().join("ark-bin");
    fs::write(&ark, "#!/bin/sh\n").unwrap();
    let record = Started {
        pid: 1,
        start_ticks: 0,
        manifest_cid: "bafy".into(),
        ark: ark.clone(),
        started_at_epoch_ms: 0,
        ..Started::default()
    };
    write_atomic(
        &dir.path().join("supervise.json"),
        &serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
    fs::set_permissions(&ark, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(recorded_ark(dir.path(), false).is_none(), "not executable");
    fs::set_permissions(&ark, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        recorded_ark(dir.path(), false),
        Some(ark.clone()),
        "read although that ark no longer runs"
    );
    fs::remove_file(&ark).unwrap();
    assert!(recorded_ark(dir.path(), false).is_none(), "gone");
}

/// The mark of a stop crosses versions of epr both ways: a record without it reads as never
/// asked, and an epr that does not know it reads the rest of the record.
#[test]
fn a_record_with_and_without_the_stop_mark_is_read_by_either_epr() {
    let plain = Started {
        pid: 7,
        start_ticks: 9,
        ..Started::default()
    };
    let written = serde_json::to_value(&plain).unwrap();
    assert!(written.get("askedToStop").is_none());
    let read: Started = serde_json::from_value(written).unwrap();
    assert!(!read.was_asked_to_stop());

    let asked = Started {
        asked_to_stop: Some(Asked {
            pid: 7,
            start_ticks: 9,
        }),
        ..plain
    };
    assert!(asked.was_asked_to_stop());
    // What an epr from before the mark knows of the record.
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Before {
        pid: u32,
        start_ticks: u64,
    }
    let before: Before = serde_json::from_value(serde_json::to_value(&asked).unwrap()).unwrap();
    assert_eq!((before.pid, before.start_ticks), (7, 9));
    // The mark names one process; the record of another ark never carries it over.
    assert!(!Started { pid: 8, ..asked }.was_asked_to_stop());
}

/// A child an ark left behind is named with the start tick it was identified by, and a signal
/// under another tick (its pid was given to another process since) reaches nobody.
#[test]
fn a_left_child_is_signalled_only_as_the_process_it_was_identified_as() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new("sleep").arg("300").spawn().unwrap();
    let (ticks, started) = proc_started(child.id()).unwrap();
    write_passport_rows(dir.path(), &[("peer", Some(child.id()), true, started)]);
    let passport = load_passport(dir.path()).unwrap().unwrap();
    let live = live_children(&passport, 0);
    let reused = signal_same(child.id(), ticks + 1, libc::SIGKILL);
    thread::sleep(Duration::from_millis(200));
    let spared = is_same_process(child.id(), ticks);
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(live, [("peer".to_owned(), child.id(), ticks)]);
    assert!(reused.is_ok() && spared, "{reused:?}");
}

/// K: a recorded pid that is alive at its recorded start tick but does not run this data
/// root's ark (here a shell waiting on stdin, recorded as its ark so the exe matches and
/// only the arguments do not) is not a running ark, and a stop refuses it in one line naming
/// the pid and what it runs, signalling nothing.
#[test]
fn a_record_whose_pid_is_not_this_ark_is_never_signalled() {
    let dir = tempfile::tempdir().unwrap();
    // On hosts with a coreutils shebang, /bin/sleep and /proc/<pid>/exe differ.
    let mut other = Command::new("/bin/sh")
        .args(["-c", "read line"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let started = Started {
        pid: other.id(),
        start_ticks: proc_stat(other.id()).unwrap().1,
        manifest_cid: "bafy".into(),
        ark: fs::canonicalize("/bin/sh").unwrap(),
        started_at_epoch_ms: epoch_ms(),
        ..Started::default()
    };
    write_atomic(
        &dir.path().join("supervise.json"),
        &serde_json::to_vec(&started).unwrap(),
    )
    .unwrap();
    let running_now = running(dir.path()).unwrap();
    let stopped = stop_ark(dir.path(), &started, &mut StopRecord::default());
    let alive = other.try_wait().unwrap().is_none();
    let _ = other.kill();
    let _ = other.wait();
    assert!(
        running_now.is_none(),
        "a pid that is not ark is not running"
    );
    assert!(alive, "nothing was signalled");
    let refused = stopped.unwrap_err();
    assert!(
        refused.starts_with(&format!("REFUSED: pid {} recorded in ", started.pid)),
        "{refused}"
    );
    assert!(
        refused.contains(&format!("runs {} -c read line,", started.ark.display())),
        "{refused}"
    );
    assert!(refused.contains("nothing was signalled"), "{refused}");
    assert_eq!(refused.lines().count(), 1, "{refused}");
}

/// K: the exe must be the recorded ark too: a start's own pid, recorded with another ark
/// path, is not taken for it; recorded rightly, it is, and stops.
#[test]
fn a_record_naming_another_ark_binary_is_not_this_ark() {
    let fixture = fixture(RECORDING_ARK);
    let started = start_ark_in(
        &mut Vec::new(),
        &fixture.data_root,
        &fixture.head,
        &fixture.head_cid,
        &fixture.ark,
        StartPlan {
            scope: Err("a test".into()),
            decline: Decline::default(),
            marks: Marks::default(),
        },
        false,
    )
    .unwrap();
    let elsewhere = fixture.data_root.join("other-ark");
    fs::copy("/bin/sh", &elsewhere).unwrap();
    // T: the proof is the exe the start read, so a mislabelled record names another one
    // there too (an older record without it proves by the ark path, as before).
    let mislabelled = Started {
        ark: elsewhere.clone(),
        exe: Some(elsewhere.clone()),
        ..started.clone()
    };
    let older = Started {
        ark: elsewhere,
        exe: None,
        ..started.clone()
    };
    assert!(!runs_recorded_ark(&older));
    let record = |started: &Started| {
        write_atomic(
            &fixture.data_root.join("supervise.json"),
            &serde_json::to_vec(started).unwrap(),
        )
        .unwrap();
    };
    record(&mislabelled);
    let running_now = running(&fixture.data_root).unwrap();
    let refused = stop_ark(&fixture.data_root, &mislabelled, &mut StopRecord::default());
    record(&started);
    let cgroup = ark_cgroup(&fixture.data_root);
    let rightly = running(&fixture.data_root).unwrap().unwrap();
    assert_eq!(
        (rightly.pid, rightly.start_ticks),
        (started.pid, started.start_ticks)
    );
    stop_and_see_gone(&fixture, &started, &cgroup, false);
    assert!(running_now.is_none());
    assert!(refused.unwrap_err().contains("nothing was signalled"));
}

/// A record whose pid is gone or recycled is not a running ark; one whose pid lives at its
/// recorded tick is not one either unless that pid runs this data root's ark (K: here it is
/// the test process itself, read as foreign).
#[test]
fn a_stale_record_is_not_a_running_ark() {
    let dir = tempfile::tempdir().unwrap();
    assert!(running(dir.path()).unwrap().is_none());
    let (_, ticks) = proc_stat(std::process::id()).unwrap();
    let record = |ticks| Started {
        pid: std::process::id(),
        start_ticks: ticks,
        manifest_cid: "bafy".into(),
        ark: "/bin/true".into(),
        started_at_epoch_ms: 0,
        ..Started::default()
    };
    write_atomic(
        &dir.path().join("supervise.json"),
        &serde_json::to_vec(&record(ticks + 7)).unwrap(),
    )
    .unwrap();
    assert!(running(dir.path()).unwrap().is_none(), "a recycled pid");
    write_atomic(
        &dir.path().join("supervise.json"),
        &serde_json::to_vec(&record(ticks)).unwrap(),
    )
    .unwrap();
    assert!(running(dir.path()).unwrap().is_none(), "not an ark");
    assert_eq!(
        foreign_record(dir.path()).map(|(pid, _)| pid),
        Some(std::process::id())
    );
}

#[test]
fn preflight_keeps_an_existing_head_with_unusable_shedding_available() {
    let head = RuntimeManifest {
        envelope: Some(ark_core::manifest::RuntimeEnvelope {
            graded: Some(ark_core::manifest::Bands {
                soft_pct: 0,
                high_pct: 80,
                hard_pct: 88,
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(head.check_declared_envelope(None).is_err());
    preflight(&head).unwrap();
}

/// Which ark a start runs: the one named by hand, else the device's `bin:ark` release unless
/// the last start set that very release aside, else what a device without a release always ran.
#[test]
fn the_current_ark_release_is_chosen_until_it_is_set_aside() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let executable = |name: &str| {
        let path = dir.path().join(name);
        fs::write(&path, b"\x7fELF").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let (recorded, released, named) = (
        executable("recorded"),
        executable("released"),
        executable("named"),
    );
    let record = |set_aside: Option<&str>| {
        write_record(
            dir.path(),
            &Started {
                ark: recorded.clone(),
                set_aside: set_aside.map(|release| SetAside {
                    release: release.to_owned(),
                    failed: Some("it exited".to_owned()),
                }),
                ..Started::default()
            },
        )
        .unwrap();
    };
    let release = || Some(("new".to_owned(), released.clone()));
    let choose = |explicit: Option<&Path>, release| {
        let choice = ark_bin_from(
            dir.path(),
            explicit.map(|p| p.as_os_str().to_owned()),
            Ok(release),
        )
        .unwrap();
        (choice.path, choice.rule)
    };

    record(None);
    assert_eq!(
        choose(None, None),
        (recorded.clone(), "recorded in supervise.json"),
        "a device with no ark release works as before"
    );
    assert_eq!(
        choose(None, release()),
        (released.clone(), "the device's current bin:ark release")
    );
    assert_eq!(choose(Some(&named), release()), (named.clone(), "ARK_BIN"));

    record(Some("new"));
    assert_eq!(choose(None, release()), (recorded.clone(), RULE_SET_ASIDE));
    record(Some("older"));
    assert_eq!(
        choose(None, release()),
        (released.clone(), "the device's current bin:ark release"),
        "bin:ark moved on"
    );
}

/// The launcher under the name `ark` runs whatever release is current, so it is refused where a
/// person names it and passed over where a record does.
#[test]
fn the_launcher_is_never_taken_for_an_ark() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| {
        let path = dir.path().join(name);
        fs::write(&path, b"\x7fELF").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let (launcher, kept) = (file("bin-launch"), file("kept"));
    let ark = dir.path().join("ark");
    std::os::unix::fs::symlink(&launcher, &ark).unwrap();
    let refused =
        ark_bin_from(dir.path(), Some(ark.clone().into_os_string()), Ok(None)).unwrap_err();
    assert!(refused.contains("the bin store's launcher"), "{refused}");
    let record = Started {
        ark,
        kept: Some(kept.clone()),
        ..Started::default()
    };
    assert_eq!(record.way_back(), Some(kept.clone()));
    write_record(dir.path(), &record).unwrap();
    assert_eq!(recorded_ark(dir.path(), false), Some(kept));
}

/// With the current release refused, no file of the store is started: the copy kept of it is, while
/// it holds the bytes it is filed under, and so is an ark somebody put elsewhere.
#[test]
fn a_refused_release_leaves_the_kept_copy_or_an_ark_from_elsewhere() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"\x7fELF the ark";
    let cid = eprfs_core::BlobCid::compute_bytes(bytes).to_string();
    let file = |below: &str, bytes: &[u8]| {
        let path = dir.path().join(below).join("ark");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let installed = file(&format!("bins/{cid}"), bytes);
    let kept = file(&format!("{KEPT_ARKS}/{cid}"), bytes);
    let elsewhere = file("by-hand", bytes);
    let refused = || Err("no verified device current".to_owned());
    let record = |ark: &Path| {
        let started = Started {
            ark: ark.to_owned(),
            kept: Some(kept.clone()),
            ..Started::default()
        };
        write_record(dir.path(), &started).unwrap();
    };
    let choose = |release| ark_bin_from(dir.path(), None, release).map(|choice| choice.path);

    record(&installed);
    assert_eq!(choose(refused()), Ok(kept.clone()));
    assert_eq!(choose(Ok(None)), Ok(installed.clone()));
    // Without a refusal a file that no longer holds its bytes is passed over just the same.
    fs::write(&installed, b"\x7fELF other bytes").unwrap();
    assert_eq!(choose(Ok(None)), Ok(kept.clone()));
    record(&elsewhere);
    assert_eq!(choose(refused()), Ok(elsewhere));
    record(&installed);
    fs::write(&kept, b"\x7fELF other bytes").unwrap();
    assert_eq!(recorded_ark(dir.path(), true), None);
}
