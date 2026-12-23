//! What one look chooses, stores and says, against a temporary store and repository.
use super::report::say;
use super::*;
use crate::bin::tests::{glibc_at_least, host_with_glibc, row, sibling_bins, two_bin_store};
use crate::device::arrival::State;
use chrono::DateTime;
use std::cell::{Cell, RefCell};
use std::os::unix::fs::PermissionsExt;

const ME: &str = "did:key:me";
const A: &str = "did:key:a";
const B: &str = "did:key:b";
const REF: &str = "refs/eprfs/updates/origin/dev";

/// A checkout whose published branch holds four commits, with a release from the second
/// installed, and the offers of sibling devices.
struct World {
    tmp: tempfile::TempDir,
    store: Store,
    commits: Vec<String>,
    installed: String,
    rows: Vec<SiblingArtifact>,
    fetches: Cell<u32>,
    drew: RefCell<Option<String>>,
}

impl World {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        run_git(&repo, &["init", "-q", "-b", "dev"]);
        let commits: Vec<String> = (0..4).map(|n| commit(&repo, &format!("c{n}"))).collect();
        run_git(&repo, &["update-ref", REF, "HEAD"]);
        let store = two_bin_store(tmp.path());
        let mut world = Self {
            tmp,
            store,
            commits,
            installed: String::new(),
            rows: Vec::new(),
            fetches: Cell::new(0),
            drew: RefCell::new(None),
        };
        let commit = world.commits[1].clone();
        world.installed = world.hold("installed", &commit);
        install(&world.store, &world.installed, &commit);
        world
    }

    fn repo(&self) -> PathBuf {
        self.tmp.path().join("repo")
    }

    /// Bytes for one release, and its CID.
    fn release(&self, name: &str) -> (PathBuf, String) {
        let dir = self.tmp.path().join("bytes").join(name);
        sibling_bins(&dir, &format!("#!/bin/sh\n# {name}\n"));
        let cid = self.store.release_cid_of(&dir).unwrap();
        (dir, cid)
    }

    /// Put a release built here from `commit` in the store, without installing it.
    fn hold(&self, name: &str, commit: &str) -> String {
        let (dir, _) = self.release(name);
        self.store
            .ingest(
                &dir.join("epr"),
                &elohim_device_runtime::bin_store::IngestOptions {
                    source_commit: Some(commit.into()),
                    tree_clean: Some(true),
                    gate_run: Some("fixture".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .cid
    }

    /// `device` offers release `name`, built from `commit`, recorded at `at`.
    fn offer(&mut self, device: &str, commit: &str, name: &str, at: &str, glibc: &[u32]) -> String {
        let (dir, release) = self.release(name);
        let stated = glibc_at_least(glibc);
        for bin in ["epr", "bin-launch"] {
            let mut row = row(device, commit, &release, bin, at);
            row.output = dir.join(bin).display().to_string();
            row.requires.clone_from(&stated.cid);
            row.requires_doc.clone_from(&stated.doc);
            row.isa_c.clone_from(&stated.isa_c);
            self.rows.push(row);
        }
        release
    }

    fn try_look(&self, refused: &[&str]) -> Result<Tool, String> {
        let host = host_with_glibc(&[2, 31]);
        let judges = Judges {
            payload_format: None,
            admit: &|_, document| sibling::admit_on(&host, document),
            fetch: &|output, dest| {
                self.fetches.set(self.fetches.get() + 1);
                fs::copy(output, dest).map(drop).map_err(|e| e.to_string())
            },
            staged: &|_, _| Ok(()),
        };
        let bins = sibling::BINS.map(str::to_owned);
        let drew = self.drew.borrow().clone();
        let offered = Offered {
            store: &self.store,
            bins: &bins,
            repo: &self.repo(),
            reference: REF,
            rows: &self.rows,
            me: ME,
            admits: &|device| !refused.contains(&device),
            drew: drew.as_deref(),
        };
        let draw = match choose(&offered, &judges)? {
            Choice::Said(tool) => return Ok(tool),
            Choice::Draw(draw) => draw,
        };
        let mut tool = draw.started();
        self.drew.borrow_mut().clone_from(&tool.drew);
        let incoming = self.tmp.path().join("incoming");
        let fetched = fetch(&self.store, &self.repo(), &incoming, &draw, &judges);
        draw.ended(&mut tool, fetched);
        Ok(tool)
    }

    fn look(&self, refused: &[&str]) -> Tool {
        self.try_look(refused).unwrap()
    }
}

fn install(store: &Store, cid: &str, commit: &str) {
    fs::write(
        store.root().join("current.json"),
        serde_json::json!({"cid": cid, "commit": commit}).to_string(),
    )
    .unwrap();
}

fn run_git(repo: &Path, args: &[&str]) -> String {
    let out = crate::process::build_command("git", args, repo, &[])
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(repo: &Path, message: &str) -> String {
    run_git(repo, &["commit", "-q", "--allow-empty", "-m", message]);
    run_git(repo, &["rev-parse", "HEAD"])
}

#[test]
fn the_newest_by_ancestry_is_stored_and_nothing_is_installed() {
    let mut world = World::new();
    let (c2, c3) = (world.commits[2].clone(), world.commits[3].clone());
    // The older build carries the later timestamp.
    world.offer(A, &c2, "two", "2026-12-22T09:00:00Z", &[2, 17]);
    let three = world.offer(A, &c3, "three", "2026-12-20T09:00:00Z", &[2, 17]);
    let head = fs::read(world.store.root().join("current.json")).unwrap();

    let tool = world.look(&[]);

    assert_eq!(tool.outcome, Outcome::Fetched, "{tool:?}");
    let fetched = tool.fetched.unwrap();
    assert_eq!((&fetched.release, &fetched.commit), (&three, &c3));
    assert_eq!(fetched.device.as_deref(), Some(A));
    assert!(world.store.verified(&three));
    assert_eq!(
        fs::read(world.store.root().join("current.json")).unwrap(),
        head
    );
    assert_eq!(world.store.current_artifact().unwrap().0, world.installed);

    // The next look finds it here and moves no byte.
    let fetches = world.fetches.get();
    assert_eq!(world.look(&[]).outcome, Outcome::Fetched);
    assert_eq!(world.fetches.get(), fetches);
}

#[test]
fn an_unpublished_older_or_revoked_offer_is_not_stored_and_says_why() {
    let mut world = World::new();
    let (older, newer) = (world.commits[0].clone(), world.commits[3].clone());
    let unpublished = commit(&world.repo(), "not pushed");
    let offers = [
        world.offer(A, &older, "older", "2026-12-22T09:00:00Z", &[2, 17]),
        world.offer(A, &unpublished, "branch", "2026-12-22T09:00:00Z", &[2, 17]),
        world.offer(
            A,
            &"d".repeat(40),
            "unknown",
            "2026-12-22T09:00:00Z",
            &[2, 17],
        ),
        world.offer(B, &newer, "revoked", "2026-12-22T09:00:00Z", &[2, 17]),
    ];

    let tool = world.look(&[B]);

    assert_eq!(tool.outcome, Outcome::NoneNewer, "{tool:?}");
    assert_eq!(world.fetches.get(), 0);
    assert!(offers.iter().all(|cid| !world.store.verified(cid)));
    let said = tool.passed_over.join("\n");
    for why in [
        "1 release(s) not newer than the installed one",
        "2 release(s) built from a commit that is not on origin/dev",
        "1 release(s) from did:key:b, which the roster on origin/dev does not admit",
    ] {
        assert!(said.contains(why), "{why}\n{said}");
    }
}

/// The store drops releases only by age, so what this updater adds has to stay at one.
#[test]
fn a_second_release_is_not_fetched_until_the_first_is_installed() {
    let mut world = World::new();
    let (c2, c3) = (world.commits[2].clone(), world.commits[3].clone());
    let two = world.offer(A, &c2, "two", "2026-12-20T09:00:00Z", &[2, 17]);
    assert_eq!(world.look(&[]).fetched.unwrap().release, two);
    let three = world.offer(A, &c3, "three", "2026-12-21T09:00:00Z", &[2, 17]);

    let tool = world.look(&[]);

    assert!(!world.store.verified(&three));
    assert_eq!(tool.outcome, Outcome::Fetched);
    assert_eq!(tool.fetched.as_ref().unwrap().release, two);
    assert_eq!(tool.newest.as_ref().unwrap().release, three);
    assert!(tool.why.unwrap().contains("is installed"));

    install(&world.store, &two, &c2);
    assert_eq!(world.look(&[]).fetched.unwrap().release, three);
}

#[test]
fn an_unrunnable_newest_is_named_and_the_next_newest_is_stored() {
    let mut world = World::new();
    let (c2, c3) = (world.commits[2].clone(), world.commits[3].clone());
    let two = world.offer(A, &c2, "two", "2026-12-20T09:00:00Z", &[2, 17]);
    let three = world.offer(B, &c3, "three", "2026-12-22T09:00:00Z", &[2, 39]);

    let tool = world.look(&[]);

    assert_eq!(tool.newest.as_ref().unwrap().release, three);
    assert_eq!(tool.fetched.as_ref().unwrap().release, two);
    assert!(tool.why.unwrap().contains("requirement-unmet"));
    assert!(!world.store.verified(&three));
}

#[test]
fn a_failed_fetch_is_not_fetched_with_its_reason() {
    let mut world = World::new();
    let c3 = world.commits[3].clone();
    world.offer(A, &c3, "three", "2026-12-20T09:00:00Z", &[2, 17]);
    for row in &mut world.rows {
        row.output = "/nonexistent".into();
    }
    let tool = world.look(&[]);
    assert_eq!(tool.outcome, Outcome::NotFetched);
    assert!(tool.fetched.is_none());
    assert!(tool.why.is_some());
}

#[test]
fn an_installed_release_off_the_published_branch_cannot_be_compared() {
    let world = World::new();
    let other = commit(&world.repo(), "not pushed");
    install(&world.store, &world.installed, &other);
    let why = world.try_look(&[]).unwrap_err();
    assert!(why.contains("nothing can be called newer"), "{why}");
}

/// A tool with one bin and its own name is chosen by the same code as epr.
#[test]
fn another_tool_is_chosen_by_its_own_bins() {
    let world = World::new();
    let (old, new) = (world.commits[1].clone(), world.commits[3].clone());
    let registry: Registry = serde_json::from_value(serde_json::json!({
        "version": 1, "tools": {"ark": {"bins": ["ark"]}}
    }))
    .unwrap();
    let store = Store::new(world.tmp.path().join("store/ark"), "ark", &registry).unwrap();
    let staged = world.tmp.path().join("ark");
    fs::create_dir_all(&staged).unwrap();
    fs::write(staged.join("ark"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(staged.join("ark"), fs::Permissions::from_mode(0o755)).unwrap();
    let cid = store.release_cid_of(&staged).unwrap();
    fs::create_dir_all(store.root()).unwrap();
    fs::rename(&staged, store.root().join(&cid)).unwrap();
    fs::write(
        store.root().join(&cid).join("record.json"),
        serde_json::json!({"cid": cid, "rcid": cid, "tool": "ark", "bins": {"ark": cid},
            "version": "fixture", "sourceCommit": old, "treeClean": true,
            "ingestedAt": "2026-12-01T00:00:00Z", "ring": "landed"})
        .to_string(),
    )
    .unwrap();
    install(&store, &cid, &old);
    let stated = glibc_at_least(&[2, 17]);
    let mut ark = row(A, &new, "ARK", "ark", "2026-12-20T09:00:00Z");
    ark.requires.clone_from(&stated.cid);
    ark.requires_doc.clone_from(&stated.doc);
    ark.isa_c.clone_from(&stated.isa_c);
    let host = host_with_glibc(&[2, 31]);
    let judges = Judges {
        payload_format: None,
        admit: &|_, document| sibling::admit_on(&host, document),
        fetch: &|_, _| Err("nothing is fetched while choosing".into()),
        staged: &|_, _| Ok(()),
    };
    let offered = Offered {
        store: &store,
        bins: &registry.tool("ark").unwrap().bins,
        repo: &world.repo(),
        reference: REF,
        rows: &[ark],
        me: ME,
        admits: &|_| true,
        drew: None,
    };
    let Choice::Draw(draw) = choose(&offered, &judges).unwrap() else {
        panic!("the newer ark is not drawn");
    };
    assert_eq!((draw.commit, draw.offers.len()), (new, 1));
    assert_eq!(draw.offers[0].release, "ARK");
}

#[test]
fn pinned_observed_and_submodule_tools_are_skipped_in_words() {
    let registry: Registry = serde_json::from_value(serde_json::json!({
        "version": 1, "tools": {
            "epr": {"bins": ["epr"], "source": {"kind": "repository"}},
            "brit": {"bins": ["brit"], "source": {"kind": "gitlink"}}
        }
    }))
    .unwrap();
    let follow = |mode, pin: Option<&str>| Follow {
        channel: "bin:epr".into(),
        mode,
        pin: pin.map(str::to_owned),
    };
    let why = |tool, follow: &Follow| skipped(&registry, tool, follow);
    assert_eq!(
        why("epr", &follow(FollowMode::Apply, Some("bafy"))).as_deref(),
        Some("pinned to bafy")
    );
    assert!(why("epr", &follow(FollowMode::Observe, None))
        .unwrap()
        .contains("only observes"));
    assert!(why("brit", &follow(FollowMode::Apply, None)).is_some());
    assert_eq!(why("epr", &follow(FollowMode::Apply, None)), None);
}

fn at(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text)
        .unwrap()
        .with_timezone(&Utc)
}

fn seen(outcome: Outcome) -> Record {
    let build = |release: &str| {
        Some(Build {
            release: release.into(),
            commit: "c".repeat(40),
            device: None,
        })
    };
    let found = outcome != Outcome::NoneNewer;
    Record {
        version: 1,
        last_run: None,
        looked_at: Some("2026-12-22T10:00:00Z".into()),
        could_not_look: None,
        tools: [(
            "epr".to_owned(),
            Tool {
                installed: build("old"),
                newest: build("new").filter(|_| found),
                fetched: build("new").filter(|_| outcome == Outcome::Fetched),
                ..Tool::new(outcome, Some("the reason".into()))
            },
        )]
        .into(),
    }
}

#[test]
fn status_says_what_is_offered_installed_and_fetched() {
    let now = at("2026-12-22T10:05:00Z");
    let say_with = |record, installed: &str| {
        let installed = installed.to_owned();
        say(&Ok(Some(record)), now, &|_| Some(installed.clone()))
    };
    let none = say_with(seen(Outcome::NoneNewer), "old");
    assert_eq!(none.state, State::Ok);
    assert!(none.line.contains("no newer release is offered"));
    assert!(none.line.contains("last look: 2026-12-22T10:00:00Z"));

    let fetched = say_with(seen(Outcome::Fetched), "old");
    assert!(fetched.line.contains("on this device, not installed"));
    assert!(!fetched.line.contains("newer still"));
    let detail = fetched.detail.join("\n");
    for part in ["installed: old", "newest available: new", "fetched: new"] {
        assert!(detail.contains(part), "{part}\n{detail}");
    }

    let failed = say_with(seen(Outcome::NotFetched), "old");
    assert_eq!(failed.state, State::Degraded);
    assert!(failed.line.contains("was not fetched: the reason"));

    // Two are newer, and only the older of them is here.
    let mut two = seen(Outcome::Fetched);
    let tool = two.tools.get_mut("epr").unwrap();
    tool.newest.as_mut().unwrap().commit = "d".repeat(40);
    let two = say_with(two, "old");
    let still = format!("{} is newer still and was not fetched", "d".repeat(12));
    assert!(two.line.contains(&still), "{}", two.line);

    // A session installed it after the look.
    assert!(say_with(seen(Outcome::Fetched), "new")
        .line
        .contains("was installed since"));
}

#[test]
fn what_could_not_be_seen_never_reads_as_up_to_date() {
    let now = at("2026-12-22T10:05:00Z");
    let old = |_: &str| Some("old".to_owned());
    let mut failed = seen(Outcome::NoneNewer);
    failed.could_not_look = Some(Failure {
        at: "2026-12-22T10:04:00Z".into(),
        why: "git fetch failed".into(),
    });
    for (case, said) in [
        (
            "damaged",
            say(&Err("updates.json is damaged".into()), now, &old),
        ),
        ("absent", say(&Ok(None), now, &old)),
        ("failed", say(&Ok(Some(failed)), now, &old)),
        (
            "stale",
            say(
                &Ok(Some(seen(Outcome::NoneNewer))),
                at("2026-12-22T12:00:00Z"),
                &old,
            ),
        ),
        (
            "no store",
            say(&Ok(Some(seen(Outcome::NoneNewer))), now, &|_| None),
        ),
        (
            "one tool",
            say(&Ok(Some(seen(Outcome::CouldNotLook))), now, &old),
        ),
    ] {
        assert_eq!(said.state, State::Unknown, "{case}");
        assert!(
            !said.line.contains("no newer release"),
            "{case}: {}",
            said.line
        );
        assert!(
            said.line.contains("could not") || said.line.contains("not looked"),
            "{case}: {}",
            said.line
        );
    }
}

#[test]
fn a_damaged_file_is_an_error_and_an_absent_one_is_not() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read(dir.path()).unwrap().is_none());
    for text in ["{\"version\":1,", "{\"version\":2,\"tools\":{}}"] {
        fs::write(dir.path().join(STATE_FILE), text).unwrap();
        assert!(read(dir.path()).is_err(), "{text}");
    }
}

#[test]
fn a_look_without_a_checkout_is_written_as_could_not_look() {
    let dir = tempfile::tempdir().unwrap();
    let nowhere = dir.path().join("nowhere");
    let error = look_and_record(&nowhere, dir.path()).unwrap_err();
    assert!(error.starts_with("could not look: "), "{error}");
    let record = read(dir.path()).unwrap().unwrap();
    assert!(record.could_not_look.unwrap().why.contains("main checkout"));
    assert_eq!(record.looked_at, None);
    let run = record.last_run.unwrap();
    assert_eq!(run.started_by, std::os::unix::process::parent_id());
    assert!(DateTime::parse_from_rfc3339(&run.finished_at).is_ok());
}

#[test]
fn a_second_updater_stops_at_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let held = arrival_work::try_lock(dir.path(), UPDATES_LOCK).unwrap();
    assert!(held.is_some());
    let said = look_and_record(dir.path(), dir.path()).unwrap();
    assert!(said.contains("another look is running"), "{said}");
    assert!(read(dir.path()).unwrap().is_none());
}

#[test]
fn the_updater_is_the_installed_release_without_epr_bin() {
    let world = World::new();
    let command = updater(&world.store, &world.repo()).unwrap();
    assert_eq!(
        Path::new(&command.program),
        world.store.current_artifact().unwrap().1
    );
    assert_eq!(command.args[..3], ["device", "updates", "run"]);
    assert_eq!(command.env.get("EPR_BIN"), Some(&None));
    assert_eq!(command.timeout, RUN_LIMIT);
}

#[test]
fn a_hung_updater_is_killed_with_its_children_and_a_crashed_one_is_reported() {
    let world = World::new();
    let script = world.tmp.path().join("updater");
    let command = |body: &str, limit: u64| {
        fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        CommandSpec {
            program: "/bin/sh".into(),
            args: vec![script.display().to_string()],
            timeout: Duration::from_millis(limit),
            ..updater(&world.store, world.tmp.path()).unwrap()
        }
    };
    let started = std::time::Instant::now();
    let why = finish(&command("sleep 60 & echo $! > child; wait", 500)).unwrap_err();
    assert!(why.contains("command-timeout"), "{why}");
    assert!(started.elapsed() < Duration::from_secs(20));
    let child = fs::read_to_string(world.tmp.path().join("child")).unwrap();
    let stat = fs::read_to_string(format!("/proc/{}/stat", child.trim())).unwrap_or_default();
    assert!(stat.is_empty() || stat.contains(") Z "), "{stat}");

    let why = finish(&command("echo broken >&2; exit 3", 10_000)).unwrap_err();
    assert_eq!(why, "broken");
}

#[test]
fn looks_are_spread_around_a_quarter_hour() {
    assert_eq!(wait(EVERY, 0), Duration::from_secs(600));
    assert_eq!(wait(EVERY, u32::MAX), Duration::from_secs(1200));
    assert!(OWN_LIMIT < RUN_LIMIT && RUN_LIMIT <= wait(EVERY, 0));
}

/// Every write to `/dev/full` fails as on a full disk. This test runs itself again with its
/// stderr there: the timer has to outlive a look it cannot report, and the deadline still ends
/// the process.
#[test]
fn a_full_disk_under_the_log_stops_neither_the_timer_nor_the_deadline() {
    const AGAIN: &str = "EPR_UPDATES_TEST_FULL_DISK";
    if std::env::var_os(AGAIN).is_some() {
        start_timer(Path::new("/nonexistent"));
        std::thread::sleep(Duration::from_secs(4));
        let alive = fs::read_dir("/proc/self/task")
            .unwrap()
            .flatten()
            .any(|task| {
                fs::read_to_string(task.path().join("comm"))
                    .is_ok_and(|name| name.trim() == "device-updates")
            });
        if !alive {
            std::process::exit(3);
        }
        end_after(Duration::from_secs(1)).unwrap();
        std::thread::sleep(Duration::from_secs(20));
        std::process::exit(4);
    }
    let full = fs::OpenOptions::new().write(true).open("/dev/full");
    let again = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--nocapture"])
        .arg("device::updates::tests::a_full_disk_under_the_log_stops_neither_the_timer_nor_the_deadline")
        .env(AGAIN, "1")
        .env(EVERY_ENV, "1")
        .env("EPR_STORE", "/nonexistent")
        .stdout(std::process::Stdio::null())
        .stderr(full.unwrap())
        .status()
        .unwrap();
    assert_eq!(
        again.code(),
        Some(1),
        "3: the timer ended; 4: the deadline did not end the run"
    );
}
