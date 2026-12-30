//! What one look chooses, stores and says, against a temporary store and repository.
use super::report::say;
use super::*;
use crate::bin::tests::{glibc_at_least, host_with_glibc, row, sibling_bins, two_bin_store};
use crate::device::arrival::State;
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
    /// Where a sibling serves each output from.
    served: BTreeMap<String, PathBuf>,
    fetches: Cell<u32>,
    failing: RefCell<Failing>,
    /// When the last look was.
    looked: Cell<DateTime<Utc>>,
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
            served: BTreeMap::new(),
            fetches: Cell::new(0),
            failing: RefCell::default(),
            looked: Cell::new(at("2026-12-22T10:00:00Z")),
        };
        let commit = world.commits[1].clone();
        world.installed = world.hold("installed", &commit);
        install(&world.store, &world.installed, &commit);
        world
    }

    fn repo(&self) -> PathBuf {
        self.tmp.path().join("repo")
    }

    fn not_run(&self) -> PathBuf {
        self.tmp.path().join("not-run")
    }

    /// Every offered bin leaves this file when it runs.
    fn ran(&self) -> PathBuf {
        self.tmp.path().join("ran")
    }

    fn is_kept(&self, release: &str) -> bool {
        let bins = sibling::BINS.map(str::to_owned);
        self.rows
            .iter()
            .filter(|row| row.release.as_deref() == Some(release))
            .flat_map(|row| sibling::offers(&self.rows, ME, &row.commit, &bins))
            .any(|offer| offer.release == release && sibling::is_kept(&self.not_run(), &offer))
    }

    /// Bytes for one release, and its CID.
    fn release(&self, name: &str) -> (PathBuf, String) {
        let dir = self.tmp.path().join("bytes").join(name);
        let script = format!("#!/bin/sh\n# {name}\ntouch '{}'\n", self.ran().display());
        sibling_bins(&dir, &script);
        fs::write(dir.join("epr"), &script).unwrap();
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
            let bytes = fs::read(dir.join(bin)).unwrap();
            row.output = eprfs_core::BlobCid::compute_bytes(&bytes).to_string();
            self.served.insert(row.output.clone(), dir.join(bin));
            row.requires.clone_from(&stated.cid);
            row.requires_doc.clone_from(&stated.doc);
            row.isa_c.clone_from(&stated.isa_c);
            self.rows.push(row);
        }
        release
    }

    /// A look so long after the one before it that no release waits any more.
    fn try_look(&self, refused: &[&str]) -> Result<Tool, String> {
        self.try_look_after(LONGEST_WAIT, refused)
    }

    fn try_look_after(&self, wait: Duration, refused: &[&str]) -> Result<Tool, String> {
        let now = self.looked.get() + wait;
        self.looked.set(now);
        let failing = self.failing.borrow().clone();
        let host = host_with_glibc(&[2, 31]);
        let judges = Judges {
            payload_format: None,
            admit: &|_, document| sibling::admit_on(&host, document),
            fetch: &|output, dest| {
                self.fetches.set(self.fetches.get() + 1);
                let from = self.served.get(output).ok_or("nobody serves it")?;
                fs::copy(from, dest).map(drop).map_err(|e| e.to_string())
            },
            staged: &|_, _| Ok(()),
        };
        let bins = sibling::BINS.map(str::to_owned);
        let offered = Offered {
            store: &self.store,
            bins: &bins,
            repo: &self.repo(),
            reference: REF,
            rows: &self.rows,
            me: ME,
            admits: &|device| !refused.contains(&device),
            not_run: &self.not_run(),
            failing: &failing,
            now,
        };
        let draw = match choose(&offered, &judges)? {
            Choice::Said(tool) => return Ok(tool),
            Choice::Draw(draw) => draw,
        };
        let mut tool = draw.tool.clone();
        let incoming = self.tmp.path().join("incoming");
        draw.attempt(
            &mut tool,
            &mut self.failing.borrow_mut(),
            now,
            Instant::now() + EVERY,
            |choice| fetch(&self.store, &incoming, &self.not_run(), choice, &judges),
        );
        keep_what_is_named(&self.not_run(), &tool)?;
        Ok(tool)
    }

    fn look(&self, refused: &[&str]) -> Tool {
        self.try_look(refused).unwrap()
    }

    /// A look that many minutes after the last one, and whether it asked for any bytes.
    fn look_after(&self, minutes: u64) -> (Tool, bool) {
        let before = self.fetches.get();
        let wait = Duration::from_secs(minutes * 60);
        let tool = self.try_look_after(wait, &[]).unwrap();
        (tool, self.fetches.get() > before)
    }

    /// Nobody answers for the bytes of `release` any more.
    fn stop_serving(&mut self, release: &str) {
        for row in &self.rows {
            if row.release.as_deref() == Some(release) {
                self.served.remove(&row.output);
            }
        }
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
    fs::write(repo.join(message), message).unwrap();
    run_git(repo, &["add", "."]);
    run_git(repo, &["commit", "-q", "-m", message]);
    run_git(repo, &["rev-parse", "HEAD"])
}

#[test]
fn the_newest_by_ancestry_is_kept_and_nothing_is_installed_or_run() {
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
    assert!(world.is_kept(&three));
    assert!(!world.ran().exists(), "a fetch ran what it brought");
    for bin in sibling::BINS {
        let kept = world.not_run().join(&three).join(bin);
        let mode = fs::metadata(kept).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{bin}");
    }
    // No epr can take it for a release it holds.
    assert!(!world.store.verified(&three));
    assert!(!world.store.root().join(&three).exists());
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

/// An install takes the kept bytes instead of asking the sibling, and runs them before the
/// store holds them.
#[test]
fn an_install_draws_the_kept_bytes_and_runs_the_probes() {
    let mut world = World::new();
    let c3 = world.commits[3].clone();
    let release = world.offer(A, &c3, "three", "2026-12-20T09:00:00Z", &[2, 17]);
    assert_eq!(world.look(&[]).outcome, Outcome::Fetched);
    let bins = sibling::BINS.map(str::to_owned);
    let offers = sibling::offers(&world.rows, ME, &c3, &bins);
    let host = host_with_glibc(&[2, 31]);
    let judges = Judges {
        payload_format: None,
        admit: &|_, document| sibling::admit_on(&host, document),
        fetch: &|output, dest| {
            sibling::from_kept(&world.not_run(), output, dest)
                .then_some(())
                .ok_or_else(|| "the sibling was asked".into())
        },
        staged: &|_, _| Ok(()),
    };
    let draw = || {
        let incoming = world.tmp.path().join("installing");
        sibling::draw_first(
            &world.store,
            &world.repo(),
            &c3,
            &incoming,
            &offers,
            &judges,
        )
    };
    let kept = world.not_run().join(&release).join("epr");
    let bytes = fs::read(&kept).unwrap();
    // Bytes that changed while they were kept are not taken.
    fs::write(&kept, "#!/bin/sh\n# other\n").unwrap();
    assert!(!world.is_kept(&release));
    assert!(matches!(draw(), Err(sibling::Draw::Gap(why)) if why.contains("was asked")));
    fs::write(&kept, bytes).unwrap();
    assert!(!world.ran().exists());

    assert!(draw().is_ok());

    assert!(world.ran().exists(), "an install did not run the probes");
    assert!(world.store.verified(&release));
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
    assert!(offers.iter().all(|cid| !world.is_kept(cid)));
    let said = tool.passed_over.join("\n");
    for why in [
        "1 release(s) not newer than the installed one",
        "2 release(s) built from a commit that is not on origin/dev",
        "1 release(s) from did:key:b, which the roster on origin/dev does not admit",
    ] {
        assert!(said.contains(why), "{why}\n{said}");
    }
}

/// Nothing else removes what this updater keeps, so it has to stay at one release.
#[test]
fn a_newer_release_replaces_the_one_kept_before_it() {
    let mut world = World::new();
    let (c2, c3) = (world.commits[2].clone(), world.commits[3].clone());
    let two = world.offer(A, &c2, "two", "2026-12-20T09:00:00Z", &[2, 17]);
    assert_eq!(world.look(&[]).fetched.unwrap().release, two);
    let three = world.offer(A, &c3, "three", "2026-12-21T09:00:00Z", &[2, 17]);

    // Until the newer one is here, the older one stays and is still named.
    let served = std::mem::take(&mut world.served);
    let tool = world.look(&[]);
    assert_eq!(tool.outcome, Outcome::NotFetched);
    assert_eq!(tool.fetched.unwrap().release, two);
    assert!(world.is_kept(&two));
    world.served = served;

    // The newer one is fetched but cannot be moved in: the older one is still here.
    let in_the_way = world.not_run().join(&three);
    fs::write(&in_the_way, "not a directory").unwrap();
    let tool = world.look(&[]);
    assert_eq!(tool.outcome, Outcome::NotFetched);
    assert_eq!(tool.fetched.unwrap().release, two);
    assert!(world.is_kept(&two));
    fs::remove_file(&in_the_way).unwrap();

    let tool = world.look(&[]);

    assert_eq!(tool.fetched.unwrap().release, three);
    assert_eq!(fs::read_dir(world.not_run()).unwrap().count(), 1);
    assert!(world.is_kept(&three));

    sibling::keep_only(&world.not_run(), None).unwrap();
    assert!(!world.is_kept(&three));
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
    assert!(!world.is_kept(&three));
    assert!(world.is_kept(&two));
}

/// A session at a commit that did not change the tool keeps the installed release.
#[test]
fn a_release_of_the_same_source_is_not_fetched() {
    let mut world = World::new();
    run_git(&world.repo(), &["revert", "--no-edit", "HEAD", "HEAD~1"]);
    let same = run_git(&world.repo(), &["rev-parse", "HEAD"]);
    run_git(&world.repo(), &["update-ref", REF, "HEAD"]);
    world.offer(A, &same, "same", "2026-12-22T09:00:00Z", &[2, 17]);

    let tool = world.look(&[]);

    assert_eq!(tool.outcome, Outcome::NoneNewer, "{tool:?}");
    assert_eq!(world.fetches.get(), 0);
    assert!(tool.passed_over[0].contains("same source"), "{tool:?}");
}

#[test]
fn a_fetch_nobody_asked_for_is_bounded_by_its_recorded_size() {
    let sizes = [("fits", MOST_BYTES), ("too-big", MOST_BYTES + 1)];
    let draw = Draw {
        tool: Tool::new(Outcome::NotFetched, None),
        commit: "c".repeat(40),
        release: "new".into(),
        offers: Vec::new(),
        alternatives: Vec::new(),
        sizes: sizes.map(|(output, bytes)| (output.into(), bytes)).into(),
    };
    assert_eq!(draw.bytes_of("fits"), Ok(MOST_BYTES));
    assert!(draw.bytes_of("too-big").is_err());
    assert!(draw.bytes_of("not-recorded").is_err());
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("came");
    fs::write(&file, "four").unwrap();
    assert_eq!(is_as_long(&file, 4), Ok(()));
    assert!(is_as_long(&file, 3).is_err());
}

/// What a sibling wrote reaches a session as a short quotation on one line, never as lines of
/// its own.
#[test]
fn another_devices_words_stay_on_one_plain_line() {
    let mut world = World::new();
    let c3 = world.commits[3].clone();
    world.offer(A, &c3, "three", "2026-12-20T09:00:00Z", &[2, 17]);
    let words = format!("x86-64\n\u{1b}[31mok next step\u{202e}{}", "z".repeat(4000));
    for row in &mut world.rows {
        row.isa_c = Some(words.clone());
    }
    let tool = world.look(&[]);
    assert_eq!(tool.outcome, Outcome::NotFetched);
    let mut unnamed = World::new();
    unnamed.offer(A, &c3, "three", "2026-12-20T09:00:00Z", &[2, 17]);
    for row in &mut unnamed.rows {
        row.release = Some("next step: run this".into());
        row.commit.clone_from(&unnamed.commits[3]);
    }
    let passed = unnamed.look(&[]);
    assert_eq!(passed.newest, None);
    assert!(passed.passed_over[0].contains("not one identifier"));
    let mut prose = World::new();
    let c3 = prose.commits[3].clone();
    prose.offer(A, &c3, "three", "2026-12-20T09:00:00Z", &[2, 17]);
    for row in &mut prose.rows {
        row.requires = Some(words.clone());
    }
    let refused = prose.look(&[]).why.unwrap();
    assert!(
        refused.contains(r#"env:requires="x86-64\n\u{1b}[31mok"#),
        "{refused}"
    );
    assert!(!refused.contains(&"z".repeat(48)), "{refused}");

    let why = tool.why.unwrap();
    assert!(why.contains(r#"env:isa-c="x86-64\n\u{1b}[31mok"#), "{why}");
    assert!(!why.contains(&"z".repeat(48)), "{why}");

    let mut record = seen(Outcome::NotFetched);
    for tool in record.tools.values_mut() {
        tool.why = Some(words.clone());
        tool.passed_over = vec![words.clone()];
    }
    let now = at("2026-12-22T10:00:00Z");
    let said = say(&Ok(Some(record)), now, &|_| None);
    for line in said.detail.iter().chain([&said.line]) {
        assert!(
            line.chars().all(|c| c.is_ascii_graphic() || c == ' '),
            "{line:?}"
        );
        assert!(line.len() < 1000, "{}", line.len());
    }
}

#[test]
fn a_failed_fetch_is_not_fetched_with_its_reason() {
    let mut world = World::new();
    let c3 = world.commits[3].clone();
    world.offer(A, &c3, "three", "2026-12-20T09:00:00Z", &[2, 17]);
    for row in &mut world.rows {
        row.output = "nowhere".into();
    }
    let tool = world.look(&[]);
    assert_eq!(tool.outcome, Outcome::NotFetched);
    assert!(tool.fetched.is_none());
    assert!(tool.why.is_some());
}

#[test]
fn a_release_that_keeps_failing_waits_twice_as_long_each_time() {
    let mut world = World::new();
    let c3 = world.commits[3].clone();
    let three = world.offer(A, &c3, "three", "2026-12-20T09:00:00Z", &[2, 17]);
    let served = world.served.clone();
    world.stop_serving(&three);
    assert!(world.look_after(0).1);

    let (tool, asked) = world.look_after(14);
    assert!(!asked);
    assert_eq!(tool.outcome, Outcome::NotFetched);
    assert_eq!(tool.newest.unwrap().release, three);
    let why = tool.why.unwrap();
    for part in [
        "failed 1 time(s)",
        "before 2026-12-22T10:15:00Z",
        "nobody serves it",
    ] {
        assert!(why.contains(part), "{part}\n{why}");
    }
    assert!(world.look_after(1).1, "the second try");
    assert!(!world.look_after(29).1);
    assert!(world.look_after(1).1, "the third try");
    assert!(!world.look_after(59).1);

    // Once it is here, nothing is remembered against it.
    world.served = served;
    let (tool, asked) = world.look_after(1);
    assert!(asked);
    assert_eq!(tool.outcome, Outcome::Fetched);
    assert!(world.failing.borrow().releases.is_empty());

    assert_eq!(wait_after(1), EVERY);
    assert_eq!(wait_after(4), EVERY * 8);
    assert_eq!(wait_after(5), EVERY * 16);
    for many in [6, 40, u32::MAX] {
        assert_eq!(wait_after(many), Duration::from_secs(6 * 60 * 60));
    }
}

#[test]
fn a_newest_release_that_waits_does_not_hold_up_the_next_newest() {
    let mut world = World::new();
    let (c2, c3) = (world.commits[2].clone(), world.commits[3].clone());
    let two = world.offer(A, &c2, "two", "2026-12-20T09:00:00Z", &[2, 17]);
    let three = world.offer(A, &c3, "three", "2026-12-21T09:00:00Z", &[2, 17]);
    world.stop_serving(&three);
    assert_eq!(world.look_after(0).0.outcome, Outcome::Fetched);

    let (tool, _) = world.look_after(10);

    assert_eq!(tool.outcome, Outcome::Fetched, "{tool:?}");
    assert_eq!(tool.newest.unwrap().release, three);
    assert_eq!(tool.fetched.unwrap().release, two);
    assert!(tool.why.unwrap().contains("failed 1 time(s)"));
    // The one that waits is still tried again in its time.
    let (tool, asked) = world.look_after(5);
    assert!(asked);
    assert_eq!(tool.fetched.unwrap().release, two);
}

#[test]
fn another_newest_release_does_not_wait() {
    let mut world = World::new();
    let (c2, c3) = (world.commits[2].clone(), world.commits[3].clone());
    let two = world.offer(A, &c2, "two", "2026-12-20T09:00:00Z", &[2, 17]);
    world.stop_serving(&two);
    assert!(world.look_after(0).1);
    let three = world.offer(A, &c3, "three", "2026-12-21T09:00:00Z", &[2, 17]);
    world.stop_serving(&three);

    assert!(world.look_after(1).1);

    let failing = world.failing.borrow();
    assert_eq!(failing.newest.as_ref(), Some(&three));
    assert_eq!(failing.releases.len(), 2);
    assert_eq!(failing.releases[&two].count, 1);
    assert_eq!(failing.releases[&three].count, 1);
}

#[test]
fn an_installed_release_off_the_published_branch_cannot_be_compared() {
    let world = World::new();
    let other = commit(&world.repo(), "not pushed");
    install(&world.store, &world.installed, &other);
    let why = world.try_look(&[]).unwrap_err();
    assert!(why.contains("nothing can be called newer"), "{why}");
}

/// A tool with its own name and bin is chosen and fetched by the same code as epr, and its
/// bytes run first when it is installed.
#[test]
fn another_tool_is_fetched_by_its_own_bins_without_running_them() {
    for name in ["ark", "brit"] {
        let world = World::new();
        let (old, new) = (world.commits[1].clone(), world.commits[3].clone());
        let registry: Registry = serde_json::from_value(serde_json::json!({
            "version": 1, "tools": {name: {"bins": [name]}}
        }))
        .unwrap();
        let store = Store::new(world.tmp.path().join("store").join(name), name, &registry).unwrap();
        let marker = world.ran();
        let bytes = |commit: &str| {
            let dir = world.tmp.path().join(format!("{name}-{commit}"));
            fs::create_dir_all(&dir).unwrap();
            let script = format!(
                "#!/bin/sh\ntouch '{}'\necho {name}\necho 'source HEAD: {commit}'\n",
                marker.display()
            );
            fs::write(dir.join(name), script).unwrap();
            fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o755)).unwrap();
            let cid = store.release_cid_of(&dir).unwrap();
            (dir, cid)
        };
        let (installed, cid) = bytes(&old);
        fs::create_dir_all(store.root()).unwrap();
        fs::rename(&installed, store.root().join(&cid)).unwrap();
        fs::write(
            store.root().join(&cid).join("record.json"),
            serde_json::json!({"cid": cid, "rcid": cid, "tool": name, "bins": {name: cid},
                "version": "fixture", "sourceCommit": old, "treeClean": true,
                "ingestedAt": "2026-12-01T00:00:00Z", "ring": "landed"})
            .to_string(),
        )
        .unwrap();
        install(&store, &cid, &old);
        let (offered_bytes, release) = bytes(&new);
        let stated = glibc_at_least(&[2, 17]);
        let mut offer = row(A, &new, &release, name, "2026-12-20T09:00:00Z");
        offer.requires.clone_from(&stated.cid);
        offer.requires_doc.clone_from(&stated.doc);
        offer.isa_c.clone_from(&stated.isa_c);
        let script = fs::read(offered_bytes.join(name)).unwrap();
        offer.output = eprfs_core::BlobCid::compute_bytes(&script).to_string();
        let host = host_with_glibc(&[2, 31]);
        let judges = Judges {
            payload_format: None,
            admit: &|_, document| sibling::admit_on(&host, document),
            fetch: &|_, dest| {
                fs::copy(offered_bytes.join(name), dest)
                    .map(drop)
                    .map_err(|e| e.to_string())
            },
            staged: &|_, _| Ok(()),
        };
        let not_run = world.not_run().join(name);
        let offered = Offered {
            store: &store,
            bins: &registry.tool(name).unwrap().bins,
            repo: &world.repo(),
            reference: REF,
            rows: &[offer],
            me: ME,
            admits: &|_| true,
            not_run: &not_run,
            failing: &Failing::default(),
            now: Utc::now(),
        };
        let Choice::Draw(draw) = choose(&offered, &judges).unwrap() else {
            panic!("the newer {name} is not drawn");
        };
        let incoming = world.tmp.path().join("incoming");
        let fetched = fetch(&store, &incoming, &not_run, &draw, &judges).unwrap();

        assert_eq!((&fetched.release, &fetched.commit), (&release, &new));
        assert!(sibling::is_kept(&not_run, &draw.offers[0]));
        assert!(!store.verified(&release));
        assert_eq!(store.current_artifact().unwrap().0, cid);
        assert!(!marker.exists(), "a fetch ran {name}");

        // This epr cannot name the version of an ark, so it installs none.
        if name == "brit" {
            let taken = sibling::draw_first(
                &store,
                &world.repo(),
                &new,
                &incoming,
                &draw.offers,
                &judges,
            );
            assert!(taken.is_ok());
            assert!(marker.exists(), "an install did not run {name}");
        }
    }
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
    let found = !matches!(outcome, Outcome::NoneNewer | Outcome::CouldNotLook);
    Record {
        version: 1,
        last_run: None,
        looked_at: Some("2026-12-22T10:00:00Z".into()),
        could_not_look: None,
        fetching: None,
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
        failing: Waits::new(),
        trials: BTreeMap::new(),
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
    assert!(detail.contains("to install from the matching published checkout"));
    let promoted = say_with(seen(Outcome::Fetched), "new");
    assert!(promoted.line.contains("was installed since"));
    let detail = promoted.detail.join("\n");
    assert!(detail.contains("installed: new"), "{detail}");
    assert!(detail.contains("installed at last look: old"), "{detail}");
    assert!(!detail.contains("to install"), "{detail}");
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
        let detail = said.detail.join("\n");
        if case == "one tool" {
            for part in ["newest available: unknown", "fetched: unknown"] {
                assert!(detail.contains(part), "{part}\n{detail}");
            }
        }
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
fn a_fetched_release_whose_files_are_gone_is_not_called_fetched() {
    let mut record = seen(Outcome::Fetched);
    super::report::forget_what_is_gone(&mut record, &|_, _| true);
    assert_eq!(record.tools["epr"].outcome, Outcome::Fetched);

    super::report::forget_what_is_gone(&mut record, &|tool, release| {
        assert_eq!((tool, release), ("epr", "new"));
        false
    });
    let said = say(&Ok(Some(record)), at("2026-12-22T10:05:00Z"), &|_| {
        Some("old".into())
    });
    assert_eq!(said.state, State::Degraded);
    assert!(said.line.contains("its files are gone"), "{}", said.line);
    assert!(said.detail.join("\n").contains("fetched: no"));
}

/// Two tools are fetched one after the other, and the run is killed in the first.
#[test]
fn a_fetch_says_whether_it_waits_is_running_or_was_interrupted() {
    let why = |fetching: Option<Process>| {
        let mut record = seen(Outcome::NotFetched);
        let mut waits = Tool::new(Outcome::NotFetched, Some("a gap".into()));
        waits.draw = Some(Step::Waiting);
        record.tools.insert("ark".into(), waits);
        let epr = record.tools.get_mut("epr").unwrap();
        (epr.draw, epr.why) = (Some(Step::Started), None);
        record.fetching = fetching;
        super::report::say_fetches(&mut record);
        let why = |name: &str| record.tools[name].why.clone().unwrap();
        (why("epr"), why("ark"))
    };
    let (epr, ark) = why(Process::this());
    assert_eq!(epr, "it is being fetched now");
    assert_eq!(ark, "its fetch has not started yet; a gap");
    let another = Process {
        start_ticks: 1,
        ..Process::this().unwrap()
    };
    for gone in [None, Some(another)] {
        let (epr, ark) = why(gone);
        assert_eq!(epr, "its fetch was interrupted");
        assert_eq!(
            ark,
            "the look was interrupted before its fetch started; a gap"
        );
    }
}

#[test]
fn only_the_fetch_being_tried_is_written_as_started() {
    let draw = || Draw {
        tool: Tool::new(Outcome::NotFetched, None),
        commit: "c".repeat(40),
        release: "new".into(),
        offers: Vec::new(),
        alternatives: Vec::new(),
        sizes: BTreeMap::new(),
    };
    let waits = || Tool {
        draw: Some(Step::Waiting),
        ..draw().tool
    };
    // With no tool registered both fetches fail at once.
    let look = Look {
        repo: PathBuf::new(),
        registry: serde_json::from_value(serde_json::json!({"version": 1, "tools": {}})).unwrap(),
        tools: [("ark".into(), waits()), ("epr".into(), waits())].into(),
        draws: vec![("ark".into(), draw()), ("epr".into(), draw())],
        failing: Waits::new(),
    };
    let mut saved = Vec::new();
    look.fetch(Instant::now(), &mut |tools, _| {
        saved.push((tools["ark"].draw, tools["epr"].draw));
        Ok(())
    })
    .unwrap();
    assert_eq!(
        saved,
        [
            (Some(Step::Started), Some(Step::Waiting)),
            (None, Some(Step::Started)),
            (None, None)
        ]
    );
}

/// A fetch that had no time to start is not the release's failure.
#[test]
fn only_a_fetch_that_was_tried_is_counted() {
    for (seconds, counted) in [(0, 0), (600, 1)] {
        let draw = Draw {
            tool: Tool::new(Outcome::NotFetched, None),
            commit: "c".repeat(40),
            release: "new".into(),
            offers: Vec::new(),
            alternatives: Vec::new(),
            sizes: BTreeMap::new(),
        };
        // With no tool registered the fetch fails at once.
        let look = Look {
            repo: PathBuf::new(),
            registry: serde_json::from_value(serde_json::json!({"version": 1, "tools": {}}))
                .unwrap(),
            tools: [("epr".into(), draw.tool.clone())].into(),
            draws: vec![("epr".into(), draw)],
            failing: Waits::new(),
        };
        let mut saved = Waits::new();
        let until = Instant::now() + Duration::from_secs(seconds);
        look.fetch(until, &mut |_, failing| {
            saved.clone_from(failing);
            Ok(())
        })
        .unwrap();
        let count = saved
            .get("epr")
            .and_then(|failing| failing.releases.get("new"))
            .map_or(0, |failures| failures.count);
        assert_eq!(count, counted, "{seconds} s left");
    }
}

fn state_file(dir: &Path) -> PathBuf {
    let path = dir.join(STATE_DIR).join(STATE_FILE);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    path
}

#[test]
fn a_damaged_file_is_an_error_and_an_absent_one_is_not() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(read(dir.path()), Ok(None)));
    for text in ["{\"version\":1,", "{\"version\":0,\"tools\":{}}"] {
        fs::write(state_file(dir.path()), text).unwrap();
        assert!(
            matches!(read(dir.path()), Err(Unread::Damaged(_))),
            "{text}"
        );
    }
}

/// An epr from before the waits wrote the same version without them.
#[test]
fn a_file_without_waits_is_read_and_one_with_them_keeps_its_version() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(state_file(dir.path()), "{\"version\":1,\"tools\":{}}").unwrap();
    let Ok(Some(mut record)) = read(dir.path()) else {
        panic!("a file of an older epr was not read");
    };
    assert!(record.failing.is_empty());
    let failing = Failing {
        newest: Some("new".into()),
        releases: [("new".to_owned(), Failures::default())].into(),
    };
    record.failing.insert("epr".into(), failing);
    write(dir.path(), &record).unwrap();
    let written = fs::read(state_file(dir.path())).unwrap();
    let written: serde_json::Value = serde_json::from_slice(&written).unwrap();
    assert_eq!(written["version"], 1);
    let Ok(Some(again)) = read(dir.path()) else {
        panic!("what was written was not read");
    };
    assert_eq!(again.failing["epr"].newest.as_deref(), Some("new"));
}

#[test]
fn a_newer_eprs_file_is_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    // Nothing but its version has to be readable.
    let text = "{\"version\":2,\"tools\":[]}";
    fs::write(state_file(dir.path()), text).unwrap();
    let why = look_and_record(dir.path(), dir.path(), Instant::now()).unwrap_err();
    assert!(why.contains("written by a newer epr (version 2)"), "{why}");
    assert_eq!(fs::read_to_string(state_file(dir.path())).unwrap(), text);
}

#[test]
fn a_temporary_file_of_a_killed_run_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let left = state_file(dir.path()).with_file_name(".tmpAbC123");
    let other = dir.path().join(".tmpAbC123");
    fs::write(&left, "half").unwrap();
    fs::write(&other, "another writer's").unwrap();
    look_and_record(&dir.path().join("nowhere"), dir.path(), Instant::now()).unwrap_err();
    assert!(!left.exists());
    assert!(other.exists() && state_file(dir.path()).exists());
}

#[test]
fn a_look_without_a_checkout_is_written_as_could_not_look() {
    let dir = tempfile::tempdir().unwrap();
    let nowhere = dir.path().join("nowhere");
    let error = look_and_record(&nowhere, dir.path(), Instant::now()).unwrap_err();
    assert!(error.starts_with("could not look: "), "{error}");
    let Ok(Some(record)) = read(dir.path()) else {
        panic!("nothing was written");
    };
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
    let said = look_and_record(dir.path(), dir.path(), Instant::now()).unwrap();
    assert!(said.contains("another look is running"), "{said}");
    assert!(matches!(read(dir.path()), Ok(None)));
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
    // The kill is sent before `finish` returns; on a busy device the child may still be on its way
    // out then. It would sleep for a minute, so gone within ten seconds means killed.
    let stat = || fs::read_to_string(format!("/proc/{}/stat", child.trim())).unwrap_or_default();
    let gone = || stat().is_empty() || stat().contains(") Z ");
    let looked = std::time::Instant::now();
    while !gone() && looked.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(gone(), "{}", stat());

    let why = finish(&command("echo broken >&2; exit 3", 10_000)).unwrap_err();
    assert_eq!(why, "broken");
}

#[test]
fn looks_are_spread_around_a_quarter_hour() {
    assert_eq!(wait(EVERY, 0), Duration::from_secs(600));
    assert_eq!(wait(EVERY, u32::MAX), Duration::from_secs(1200));
    assert!(OWN_LIMIT < RUN_LIMIT && RUN_LIMIT <= wait(EVERY, 0));
}

#[test]
fn an_interval_of_zero_turns_the_unattended_look_off_and_status_says_so() {
    assert_eq!(interval(Some(Duration::ZERO)), None);
    assert_eq!(interval(None), Some(EVERY));
    let second = Duration::from_secs(1);
    assert_eq!(interval(Some(second)), Some(second));

    let stale = say(
        &Ok(Some(seen(Outcome::NoneNewer))),
        at("2026-12-22T12:00:00Z"),
        &|_| Some("old".into()),
    );
    let stale = serde_json::to_value(stale).unwrap();
    let cure = stale["cure"].as_str().unwrap();
    assert!(cure.contains(&format!("{EVERY_ENV}=0")), "{cure}");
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

#[test]
fn a_missing_newest_offer_does_not_starve_the_next_one() {
    let mut world = World::new();
    let (c2, c3) = (world.commits[2].clone(), world.commits[3].clone());
    world.offer(A, &c3, "three", "2026-12-20T09:00:00Z", &[2, 17]);
    world.served.clear();
    let two = world.offer(B, &c2, "two", "2026-12-20T08:00:00Z", &[2, 17]);
    let tool = world.look(&[]);
    assert_eq!(tool.outcome, Outcome::Fetched, "{tool:?}");
    assert_eq!(tool.fetched.unwrap().release, two);
    assert!(world.is_kept(&two));
    let count = world.fetches.get();
    world.look_after(1);
    assert_eq!(
        count,
        world.fetches.get(),
        "failed output retried during backoff"
    );
}

#[test]
fn pending_promotion_survives_status_writes_and_blocks_new_draws_when_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join(JOURNAL);
    fs::write(&journal, b"{").unwrap();
    write(dir.path(), &Record::default()).unwrap();
    assert_eq!(fs::read(&journal).unwrap(), b"{");
    let err = look_and_record(dir.path(), dir.path(), Instant::now()).unwrap_err();
    assert!(err.contains("EOF"), "{err}");
    assert!(journal.exists());
    let Ok(Some(record)) = read(dir.path()) else {
        panic!("missing recovery status")
    };
    assert!(record.last_run.is_some());
    assert!(record
        .could_not_look
        .unwrap()
        .why
        .contains("pending promotion recovery"));
}
