//! `epr device updates` on a whole device: its own key, roster, checkout, store and daemon, all in
//! temporary directories.
#![cfg(feature = "peer")]

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use elohim_device_runtime::bin_store::{Registry, Store};
use elohim_device_runtime::flock::Flock;
use elohim_epr_cli::actor::{
    device_authorize, device_bind, device_contest, device_endpoint, device_enroll, witness,
};
use elohim_epr_cli::device_key::{self, DeviceKey};
use elohim_epr_rea::{
    atom_cid, AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb, SidecarFlowStore,
};
use eprfs_core::BlobCid;

struct Device {
    base: tempfile::TempDir,
    key: DeviceKey,
    sibling: DeviceKey,
}

/// A script installed as epr that a look never runs.
const IDLE: &str = "#!/bin/sh\n";

impl Device {
    /// A device that stands on its person's roster beside one sibling, published on `origin`,
    /// with `script` installed as its epr.
    fn new(script: &str) -> Self {
        let device = Self::alone(script);
        let repo = device.path("repo");
        let roster = device.publish("enroll", |root| device.enroll_sibling(root));
        git(&repo, &["fetch", "-q", "origin"]);
        git(&repo, &["merge", "-q", "--ff-only", &roster]);
        device.install(script, &roster);
        device
    }

    /// The same device before it had a sibling.
    fn alone(script: &str) -> Self {
        let base = tempfile::tempdir().unwrap();
        let key = |name: &str| DeviceKey::load_or_generate(&base.path().join(name)).unwrap();
        let device = Device {
            key: key("key/ed25519.seed"),
            sibling: key("sibling/ed25519.seed"),
            base,
        };
        let repo = device.path("repo");
        fs::create_dir_all(repo.join(".epr-meta")).unwrap();
        fs::write(
            repo.join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:ethosengine/elohim\n",
        )
        .unwrap();
        git(&repo, &["init", "-q", "-b", "dev"]);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "start"]);
        witness(
            &repo,
            "human:matthew",
            "agent:orchestrator@claude-opus-5-5",
            "s1",
            "operator of this stewarded device; present in this session",
            false,
            &device.key,
        )
        .unwrap();
        let id = device.epr(&["peer", "id"]);
        assert!(id.status.success(), "{}", text(&id.stderr));
        device_endpoint(&repo, None, text(&id.stdout).trim(), &device.key).unwrap();
        git(&repo, &["add", "-A", "-f"]);
        git(&repo, &["commit", "-q", "-m", "fixture"]);
        git(
            device.base.path(),
            &["clone", "-q", "--bare", "repo", "origin.git"],
        );
        let origin = device.path("origin.git");
        git(
            &repo,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );
        git(&repo, &["fetch", "-q", "origin"]);
        // Anything that starts a build finds these first.
        for name in ["cargo", "rustc"] {
            let program = device.path("path").join(name);
            fs::create_dir_all(program.parent().unwrap()).unwrap();
            let ran = device.path("built");
            fs::write(&program, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        }
        device.install(script, &git(&repo, &["rev-parse", "HEAD"]));
        device
    }

    fn enroll_sibling(&self, root: &Path) {
        let request = device_enroll(root, "matthew", &self.sibling).unwrap();
        let request = serde_json::to_string(&request).unwrap();
        let grant = device_authorize(root, &request, &self.key).unwrap();
        device_bind(root, &serde_json::to_string(&grant).unwrap(), &self.sibling).unwrap();
        let id = self
            .command()
            .env(
                device_key::DEVICE_KEY_ENV,
                self.path("sibling/ed25519.seed"),
            )
            .env("XDG_CONFIG_HOME", self.path("sibling-config"))
            .args(["peer", "id"])
            .output()
            .unwrap();
        device_endpoint(root, None, text(&id.stdout).trim(), &self.sibling).unwrap();
    }

    /// Commit `change` to the published branch from another checkout, and return the commit.
    fn publish(&self, name: &str, change: impl FnOnce(&Path)) -> String {
        git(self.base.path(), &["clone", "-q", "origin.git", name]);
        let root = self.path(name);
        change(&root);
        git(&root, &["add", "-A", "-f"]);
        git(&root, &["commit", "-q", "--allow-empty", "-m", name]);
        git(&root, &["push", "-q", "origin", "HEAD:dev"]);
        git(&root, &["rev-parse", "HEAD"])
    }

    /// The sibling's record of a release built from `commit`, as this device folded it.
    fn offer(&self, commit: &str) {
        let cid = |what: &str| atom_cid(&format!("{what} {commit}")).unwrap();
        self.offer_as(commit, &cid("release").to_string(), cid);
    }

    fn offer_as(&self, commit: &str, release: &str, output: impl Fn(&str) -> cid::Cid) {
        let requires = serde_json::to_vec(&serde_json::json!([
            {"axis": "arch", "source": "extracted",
                "predicate": {"kind": "equal", "value": std::env::consts::ARCH}},
            {"axis": "os", "source": "extracted",
                "predicate": {"kind": "equal", "value": "linux"}},
        ]))
        .unwrap();
        let cid = |what: &str| atom_cid(&format!("{what} {commit}")).unwrap();
        let mut store = SidecarFlowStore::open(&self.path("repo")).unwrap();
        for bin in ["epr", "bin-launch"] {
            let output = output(bin);
            let event = FlowEvent {
                action: ReaVerb::Produce,
                provider: AgentRef(self.sibling.did_key()),
                receiver: AgentRef(self.sibling.did_key()),
                resource: output,
                quantity: Magnitude::Count {
                    value: 1.0,
                    unit: "blob".into(),
                },
                process: None,
                in_scope_of: cid("scope"),
                fulfills: Vec::new(),
                satisfies: Vec::new(),
                occurred_at: "2026-12-22T00:00:00Z".into(),
                classified_as: vec![
                    "custody-blob".into(),
                    output.to_string(),
                    "reason:produce".into(),
                    "measure:artifact-produce@1".into(),
                    format!("manifest:{}", cid("manifest")),
                    format!("env:key={}", cid("key")),
                    format!("env:output={output}"),
                    "env:bytes=1".into(),
                    format!("env:commit={commit}"),
                    format!("env:release={release}"),
                    format!("env:release-bin={bin}"),
                    format!(
                        "env:requires={}",
                        eprfs_core::BlobCid::compute_bytes(&requires)
                    ),
                    format!("env:requires-doc={}", URL_SAFE_NO_PAD.encode(&requires)),
                    "env:isa-c=x86-64".into(),
                    "env:payload-formats=blob-store-v1,directory-v1".into(),
                    format!("via:{}", self.sibling.did_key()),
                ],
            };
            store.append(FlowRecord::Event(event)).unwrap();
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.base.path().join(name)
    }

    fn install(&self, script: &str, commit: &str) {
        let registry: Registry = serde_json::from_value(serde_json::json!({
            "version": 1, "tools": {"epr": {"bins": ["epr"]}}
        }))
        .unwrap();
        let root = self.path("epr-store");
        fs::create_dir_all(&root).unwrap();
        let store = Store::new(&root, "epr", &registry).unwrap();
        fs::write(root.join("epr"), script).unwrap();
        fs::set_permissions(root.join("epr"), fs::Permissions::from_mode(0o755)).unwrap();
        let cid = store.release_cid_of(&root).unwrap();
        fs::create_dir_all(root.join(&cid)).unwrap();
        fs::rename(root.join("epr"), root.join(&cid).join("epr")).unwrap();
        let at = "2026-12-01T00:00:00Z";
        fs::write(
            root.join(&cid).join("record.json"),
            serde_json::json!({"cid": cid, "rcid": cid, "tool": "epr", "bins": {"epr": cid},
                "version": "fixture", "sourceCommit": commit, "treeClean": true,
                "ingestedAt": at, "landedAt": at, "ring": "landed"})
            .to_string(),
        )
        .unwrap();
        fs::write(
            root.join("current.json"),
            serde_json::json!({"cid": cid, "commit": commit}).to_string(),
        )
        .unwrap();
        assert!(store.verified(&cid));
    }

    fn command(&self) -> Command {
        let mut path = self.path("path").into_os_string();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap());
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .current_dir(self.path("repo"))
            .env(device_key::DEVICE_KEY_ENV, self.path("key/ed25519.seed"))
            .env("HOME", self.base.path())
            .env("XDG_CONFIG_HOME", self.path("config"))
            .env("XDG_CACHE_HOME", self.path("cache"))
            .env("BIN_STORE", self.path("stores"))
            .env("EPR_STORE", self.path("epr-store"))
            .env("EPR_PAYLOAD_STORE", self.path("payload"))
            .env("EPR_BIN", env!("CARGO_BIN_EXE_epr"))
            .env("PATH", path)
            // A test that goes wrong ends in a minute, not in the updater's own nine.
            .env("EPR_UPDATES_LIMIT_S", "60")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        for name in [
            "GIT_SSH_COMMAND",
            "BRIT_STORE",
            "EPR_BIN_TOOLS",
            "ELOHIM_RUNTIME_CONFIG_PATH",
            "ELOHIM_RUNTIME_MANIFEST_PATH",
            "EPR_PEER_RELAY_URL",
            "EPR_PEER_RELAYS",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_SESSION_ID",
            "ELOHIM_SESSION_ID",
        ] {
            command.env_remove(name);
        }
        command
    }

    fn epr(&self, args: &[&str]) -> Output {
        self.command().args(args).output().expect("epr runs")
    }

    fn state(&self) -> PathBuf {
        self.path("key/arrival/updates/updates.json")
    }

    fn status(&self) -> String {
        text(&self.epr(&["device", "updates", "status"]).stdout)
    }

    fn try_hold(&self, lock: &str) -> Option<Flock> {
        let dir = self.path("key/arrival");
        fs::create_dir_all(&dir).unwrap();
        Flock::try_exclusive(fs::File::create(dir.join(lock)).unwrap())
            .unwrap()
            .ok()
    }

    fn hold(&self, lock: &str) -> Flock {
        self.try_hold(lock).unwrap()
    }

    /// Stand in for a peer daemon that takes every fetch and answers none.
    fn silent_daemon(&self) -> Flock {
        let dir = self.path("config/epr/peer");
        fs::create_dir_all(&dir).unwrap();
        Flock::try_exclusive(fs::File::create(dir.join("serve.lock")).unwrap())
            .unwrap()
            .unwrap()
    }

    fn current(&self) -> Vec<u8> {
        fs::read(self.path("epr-store/current.json")).unwrap()
    }

    fn fetch_is_queued(&self) -> bool {
        fs::read_dir(self.path("config/epr/peer/fetch-queue"))
            .is_ok_and(|mut queue| queue.next().is_some())
    }
}

fn within(seconds: u64, what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !done() {
        assert!(Instant::now() < deadline, "not within {seconds} s: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn git(root: &Path, args: &[&str]) -> String {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", text(&out.stderr));
    text(&out.stdout).trim().to_owned()
}

#[test]
fn a_look_waits_for_no_lock_and_then_says_what_it_saw() {
    let device = Device::new(IDLE);
    for lock in ["updates.lock", "worker.lock"] {
        assert!(!device.state().exists(), "{lock}");
        let held = device.hold(lock);
        let out = device.epr(&["device", "updates", "run"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(text(&out.stdout).contains("skipped"), "{lock}");
        drop(held);
    }
    // The skip is written with the process that started it, and it is not a look.
    let state = fs::read(device.state()).unwrap();
    let state: serde_json::Value = serde_json::from_slice(&state).unwrap();
    assert_eq!(state["lastRun"]["startedBy"], std::process::id());
    assert!(state["lookedAt"].is_null());
    let status = device.status();
    assert!(status.starts_with("could not look lately"), "{status}");

    let head = device.current();
    let out = device.epr(&["device", "updates", "run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let status = device.status();
    assert!(
        status.contains("epr: no newer release is offered"),
        "{status}"
    );
    assert!(status.contains("brit: not looked for"), "{status}");
    assert_eq!(device.current(), head);
}

/// A session start that finds `worker.lock` held follows nothing, so a look does not hold it
/// while it reads.
#[test]
fn a_look_holds_no_lock_a_session_needs_while_it_reads() {
    let device = Device::new(IDLE);
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let (reading, go) = (device.path("reading"), device.path("go"));
    let program = device.path("path/git");
    fs::write(
        &program,
        format!(
            "#!/bin/sh\ncase \" $* \" in *' rev-list '*)\n  touch '{}'\n  \
             while [ ! -e '{}' ]; do sleep 0.05; done;;\nesac\nexec '{}' \"$@\"\n",
            reading.display(),
            go.display(),
            real.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let mut run = device.command();
    let mut run = Serving(run.args(["device", "updates", "run"]).spawn().unwrap());
    within(30, "the history is read", || reading.exists());

    drop(device.try_hold("worker.lock").expect("worker.lock is free"));

    fs::write(&go, "").unwrap();
    assert!(run.0.wait().unwrap().success());
    let status = device.status();
    assert!(status.contains("no newer release is offered"), "{status}");
}

/// The published branch moves for the updater alone, and a lock its killed fetch left behind
/// does not stop the next one.
#[test]
fn a_look_does_not_move_the_checkouts_own_branches() {
    let device = Device::new(IDLE);
    let repo = device.path("repo");
    let newer = device.publish("newer", |_| {});
    let refs = || {
        git(
            &repo,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/heads",
                "refs/remotes",
            ],
        )
    };
    let before = refs();
    assert!(!before.contains(&newer));
    let own = "refs/eprfs/updates/origin/dev";
    let lock = repo.join(".git").join(format!("{own}.lock"));
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, "").unwrap();

    let out = device.epr(&["device", "updates", "run"]);

    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(refs(), before);
    assert_eq!(git(&repo, &["rev-parse", own]), newer);
    let fetch_head = fs::read(repo.join(".git/FETCH_HEAD")).unwrap_or_default();
    assert!(!text(&fetch_head).contains(&newer));
}

/// While the bytes are on their way a session start can work, a second updater cannot, and a
/// kill leaves the newer release named.
#[test]
fn a_run_killed_while_fetching_leaves_what_is_newer_and_blocks_no_session() {
    let device = Device::new(IDLE);
    let newer = device.publish("newer", |_| {});
    device.offer(&newer);
    let head = device.current();
    let _daemon = device.silent_daemon();
    let run = || device.command().args(["device", "updates", "run"]).spawn();
    let mut fetching = Serving(run().unwrap());
    within(30, "a queued fetch", || device.fetch_is_queued());

    drop(device.try_hold("worker.lock").expect("worker.lock is free"));
    assert!(device.try_hold("updates.lock").is_none());
    let second = device.epr(&["device", "updates", "run"]);
    assert!(text(&second.stdout).contains("another look is running"));

    let status = device.status();
    assert!(status.contains("it is being fetched now"), "{status}");
    fetching.0.kill().unwrap();
    fetching.0.wait().unwrap();
    let status = device.status();
    let offered = format!("a newer release ({}) is offered", &newer[..12]);
    assert!(status.contains(&offered), "{status}");
    assert!(status.contains("its fetch was interrupted"), "{status}");
    assert!(!status.contains("no newer"), "{status}");
    assert_eq!(device.current(), head);
    assert!(!device.path("built").exists(), "a look started a build");
}

/// Bytes a look kept are neither run nor fetched again: not by the next look, and not by the
/// follow that installs them, which judges them as it judges a sibling's.
#[test]
fn kept_bytes_are_not_run_by_a_look_and_a_follow_takes_them() {
    let device = Device::new(IDLE);
    let newer = device.publish("newer", |_| {});
    let registry: Registry = serde_json::from_value(serde_json::json!({
        "version": 1, "tools": {"epr": {"bins": ["epr", "bin-launch"]}}
    }))
    .unwrap();
    let store = Store::new(device.path("unused"), "epr", &registry).unwrap();
    let ran = device.path("ran");
    let bytes = device.path("bytes");
    fs::create_dir_all(&bytes).unwrap();
    for bin in ["epr", "bin-launch"] {
        let script = format!("#!/bin/sh\n# {bin}\ntouch '{}'\n", ran.display());
        fs::write(bytes.join(bin), script).unwrap();
        fs::set_permissions(bytes.join(bin), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let release = store.release_cid_of(&bytes).unwrap();
    device.offer_as(&newer, &release, |bin| {
        *BlobCid::compute_bytes(&fs::read(bytes.join(bin)).unwrap()).as_cid()
    });
    let not_run = device.path("stores/incoming/not-run/epr");
    fs::create_dir_all(&not_run).unwrap();
    fs::rename(&bytes, not_run.join(&release)).unwrap();
    let _daemon = device.silent_daemon();
    let head = device.current();

    let out = device.epr(&["device", "updates", "run"]);

    assert!(out.status.success(), "{}", text(&out.stderr));
    let status = device.status();
    assert!(status.contains("on this device, not installed"), "{status}");
    assert!(!device.fetch_is_queued());
    assert!(!ran.exists(), "a look ran what it keeps");

    let repo = device.path("repo");
    git(&repo, &["fetch", "-q", "origin"]);
    git(&repo, &["merge", "-q", "--ff-only", &newer]);
    let log = device.path("follow");
    let mut follow = device.command();
    follow
        .args(["bin", "follow", "--tool", "epr", "--repo"])
        .arg(&repo)
        .env("EPR_FOLLOW_SIBLING", "1")
        .stderr(fs::File::create(&log).unwrap());
    let mut follow = Serving(follow.spawn().unwrap());
    within(60, "the follow ended", || {
        assert!(!device.fetch_is_queued(), "the follow asked the sibling");
        follow.0.try_wait().unwrap().is_some()
    });
    // A script states no requirement of its own, so the follow stops at the check that comes
    // before anything runs. It got that far with bytes nobody sent.
    let said = fs::read_to_string(&log).unwrap();
    assert!(said.contains("nothing drawn from a sibling"), "{said}");
    assert!(said.contains("what its drawn bytes require"), "{said}");
    assert!(!ran.exists());
    assert_eq!(device.current(), head);
}

/// Nobody has to be there to kill it: a fetch nobody answers is withdrawn before the limit and
/// said, and at the limit a run ends with its git command.
#[test]
fn a_run_ends_itself_and_its_git_at_its_limit() {
    let device = Device::new(IDLE);
    let newer = device.publish("newer", |_| {});
    device.offer(&newer);
    let run = |limit: &str| {
        let mut run = device.command();
        run.args(["device", "updates", "run"])
            .env("EPR_UPDATES_LIMIT_S", limit);
        let mut run = Serving(run.spawn().unwrap());
        within(30, "the run ended", || run.0.try_wait().unwrap().is_some());
        let ended = run.0.wait().unwrap();
        drop(
            device
                .try_hold("updates.lock")
                .expect("updates.lock is free"),
        );
        ended.success()
    };
    let daemon = device.silent_daemon();
    assert!(run("8"));
    assert!(!device.fetch_is_queued());
    let status = device.status();
    assert!(status.contains("it was withdrawn"), "{status}");
    // The next look is a process of its own. It still knows of the failure and fetches nothing.
    assert!(run("8"));
    assert!(!device.fetch_is_queued());
    let status = device.status();
    assert!(status.contains("failed 1 time(s) in a row"), "{status}");
    drop(daemon);

    // A remote that accepts and never answers.
    let remote = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("git://{}/nothing", remote.local_addr().unwrap());
    git(&device.path("repo"), &["remote", "set-url", "origin", &url]);
    assert!(!run("4"));
    let (mut connection, _) = remote.accept().unwrap();
    let still_there = fs::read_dir("/proc").unwrap().flatten().any(|entry| {
        fs::read(entry.path().join("cmdline"))
            .is_ok_and(|line| text(&line).contains(&remote.local_addr().unwrap().to_string()))
    });
    assert!(!still_there, "git outlived the run");
    // Its end of the connection is closed too.
    connection
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let read = std::io::Read::read_to_end(&mut connection, &mut Vec::new());
    assert!(read.is_ok(), "{read:?}");
}

#[test]
fn a_look_asks_nobody_for_a_password() {
    let device = Device::new(IDLE);
    let log = device.path("ssh");
    let ssh = device.path("fake-ssh");
    fs::write(
        &ssh,
        format!(
            "#!/bin/sh\necho \"$* [$GIT_ASKPASS$SSH_ASKPASS] $GIT_TERMINAL_PROMPT\" >> '{}'\nexit 1\n",
            log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
    let repo = device.path("repo");
    git(
        &repo,
        &["remote", "set-url", "origin", "ssh://nowhere.invalid/repo"],
    );
    git(&repo, &["config", "core.sshCommand", ssh.to_str().unwrap()]);

    let out = device
        .command()
        .args(["device", "updates", "run"])
        .env("GIT_ASKPASS", "/bin/false")
        .env("SSH_ASKPASS", "/bin/false")
        .output()
        .unwrap();

    assert!(!out.status.success());
    let log = fs::read_to_string(log).unwrap();
    let last = log.lines().last().unwrap();
    assert!(last.contains("BatchMode=yes"), "{last}");
    assert!(last.ends_with("[] 0"), "{last}");
}

#[test]
fn a_device_revoked_on_the_published_branch_is_not_drawn_from() {
    let device = Device::new(IDLE);
    let newer = device.publish("newer", |_| {});
    device.offer(&newer);
    let _daemon = device.silent_daemon();
    // The checkout never hears of the revocation.
    device.publish("revoke", |root| {
        let sibling = device.sibling.did_key();
        device_contest(root, None, &sibling, "it was lost", &device.key).unwrap();
    });

    let out = device.epr(&["device", "updates", "run"]);

    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!device.fetch_is_queued());
    let status = device.status();
    assert!(
        status.contains("epr: no newer release is offered"),
        "{status}"
    );
    let why = format!(
        "from {}, which the roster on origin/dev does not admit",
        device.sibling.did_key()
    );
    assert!(status.contains(&why), "{status}");
}

#[test]
fn a_sibling_this_checkout_does_not_know_yet_is_named() {
    let device = Device::alone(IDLE);
    let newer = device.publish("enroll", |root| device.enroll_sibling(root));
    device.offer(&newer);

    let out = device.epr(&["device", "updates", "run"]);

    assert!(out.status.success(), "{}", text(&out.stderr));
    let status = device.status();
    let first = status.lines().next().unwrap();
    assert!(first.contains("epr: could not look"), "{status}");
    assert!(first.contains(&device.sibling.did_key()), "{status}");
    assert!(!status.contains("no newer"), "{status}");
}

#[test]
fn a_device_with_no_network_says_it_could_not_look() {
    let device = Device::new(IDLE);
    assert!(device.epr(&["device", "updates", "run"]).status.success());
    fs::rename(device.path("origin.git"), device.path("gone")).unwrap();

    let out = device.epr(&["device", "updates", "run"]);

    assert!(!out.status.success());
    let status = device.status();
    let first = status.lines().next().unwrap();
    assert!(first.starts_with("could not look at "), "{status}");
    assert!(first.contains("git fetch failed"), "{status}");
    assert!(!first.contains("no newer"), "{status}");
    let json = device.epr(&["device", "updates", "status", "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(json["state"], "unknown");
    // The look that finished before it is still there.
    assert!(json["record"]["lookedAt"].is_string());
}

struct Serving(Child);
impl Drop for Serving {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_running_daemon_starts_the_installed_updater_once_and_a_hung_one_holds_nothing() {
    // The installed epr records how it was started, then hangs.
    let device = Device::new(
        "#!/bin/sh\necho \"$0 $* EPR_BIN=${EPR_BIN-unset}\" >> \"$STARTED\"\nexec sleep 12\n",
    );
    let log = device.path("started");
    let policy = device.path("pool-policy.json");
    fs::write(
        &policy,
        r#"{"berth": {"channel": {"crosses": {"dev-berth-events@1": ["claim", "release"]}}}}"#,
    )
    .unwrap();
    let mut serving = Serving(
        device
            .command()
            .args(["peer", "serve", "--listen", "127.0.0.1:0", "--root"])
            .arg(device.path("repo"))
            .arg("--policy")
            .arg(&policy)
            .env("EPR_UPDATES_EVERY_S", "1")
            .env("STARTED", &log)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut line = String::new();
    BufReader::new(serving.0.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(
        line.starts_with(elohim_epr_cli::peer::SERVING_LINE),
        "{line}"
    );

    within(20, "an updater started", || log.exists());
    // Several intervals pass while the first updater hangs.
    std::thread::sleep(Duration::from_secs(4));
    let started = fs::read_to_string(&log).expect("the daemon started an updater");
    assert_eq!(started.lines().count(), 1, "{started}");
    assert!(started.contains("/epr-store/"), "{started}");
    assert!(started.contains("device updates run --root"), "{started}");
    assert!(started.contains("EPR_BIN=unset"), "{started}");

    // SAFETY: the pid is this test's own live child, and kill keeps no pointer.
    assert_eq!(
        unsafe { libc::kill(serving.0.id() as i32, libc::SIGTERM) },
        0
    );
    within(8, "the daemon stopped with an updater hung", || {
        serving.0.try_wait().unwrap().is_some()
    });
    assert!(serving.0.wait().unwrap().success());
}
