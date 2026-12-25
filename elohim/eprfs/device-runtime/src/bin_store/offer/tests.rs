//! A follow offers the epr release it compiled, and nothing else, without changing the follow.
use super::*;

/// The producer's outcome line at its real length: a CID is 59 characters.
fn produced() -> String {
    let cid = |letter: &str| format!("bafkr4i{}", letter.repeat(52));
    format!(
        "epr producer put: release {} at bbbbbbbbbbbb, epr {}, bin-launch {} (crosses)",
        cid("r"),
        cid("e"),
        cid("b")
    )
}

fn producer_says(success: bool, stdout: &str, stderr: &str) -> Option<CommandOutput> {
    Some(CommandOutput {
        success,
        stdout: stdout.into(),
        stderr: stderr.into(),
    })
}

/// An epr device one landed release behind its checkout, which builds and whose producer offers.
fn builder() -> Fixture {
    let f = follow_fixture_without_release();
    producer_script(&f, "set -u\nPRODUCER_PROTOCOL=2\n");
    {
        let mut state = f.state.lock().unwrap();
        state.build_success = true;
        state.producer = producer_says(true, &format!("a note\n[gate] {}\n", produced()), "");
    }
    f
}

/// The producer as this checkout holds it. The fixture answers for it, so only its text counts.
fn producer_script(f: &Fixture, text: &str) {
    let script = f.path("genesis/orchestrator/eprfs-produce.sh");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(script, text).unwrap();
}

/// Build in this device's slot and register the release at `commit` as `gate`'s, outside a follow.
fn hold(f: &Fixture, commit: &str, gate: &str) -> Release {
    f.store
        .build_release(f.tmp.path(), commit, gate, &mut Vec::new(), &|_| None)
        .unwrap()
}

fn follow(f: &Fixture) -> Result<(Value, Option<FollowBuilt>)> {
    f.store.follow_declared_with(
        f.tmp.path(),
        None,
        &apply_follow(),
        &FollowBuild::builder(),
        &|_| None,
    )
}

/// What a follow that landed returned, and the release it landed.
fn follow_lands(f: &Fixture) -> (Value, Option<FollowBuilt>, Release) {
    let (value, built) = follow(f).unwrap();
    let head = f.store.head("current").unwrap();
    assert_eq!(value["attempt"], json!({"outcome": "landed", "head": head}));
    let release = f.store.record(&head).unwrap();
    (value, built, release)
}

fn offer(f: &Fixture, followed: &Value, built: Option<&FollowBuilt>) -> Option<String> {
    f.store.offer_followed(f.tmp.path(), followed, built)
}

fn producer_calls(f: &Fixture) -> usize {
    let state = f.state.lock().unwrap();
    state.calls.iter().filter(|c| c.program == "bash").count()
}

/// Nothing was offered, and the one line names the release and `why`.
fn assert_not_offered(
    f: &Fixture,
    followed: &Value,
    built: Option<&FollowBuilt>,
    release: &Release,
    why: &str,
) {
    let line = offer(f, followed, built).unwrap();
    let opening = format!(
        "{} release {} not offered to this person's other devices: ",
        f.store.tool(),
        release.cid
    );
    assert!(line.starts_with(&opening), "{line}");
    assert!(line.contains(why), "{line}");
    assert_eq!(line.lines().count(), 1, "{line}");
    assert_eq!(producer_calls(f), 0, "the producer never ran");
}

#[test]
fn a_follow_offers_the_release_it_built_once_it_is_the_healthy_head() {
    let f = builder();
    let (followed, built, release) = follow_lands(&f);
    assert_eq!(cargo_build_calls(&f), 1, "this follow compiled it");
    let line = offer(&f, &followed, built.as_ref()).unwrap();
    assert!(produced().len() > 240, "longer than a refusal's detail");
    assert_eq!(line, produced());

    let calls = f.state.lock().unwrap().calls.clone();
    let build = calls
        .iter()
        .find(|c| c.program == "cargo" && c.args[0] == "build")
        .unwrap();
    // The producer replays the gate's build, so the follow's must be the same one.
    assert_eq!(
        build.args,
        [
            "build",
            "--locked",
            "-p",
            "elohim-epr-cli",
            "--bin",
            "epr",
            "-p",
            "elohim-device-runtime",
            "--bin",
            "bin-launch",
            "--features",
            "elohim-epr-cli/blob-store",
            "--offline"
        ]
    );
    // The last of each: landing the older head made the same health calls.
    let at = |what: &str, found: &dyn Fn(&CommandSpec) -> bool| {
        calls
            .iter()
            .rposition(found)
            .unwrap_or_else(|| panic!("no {what} call"))
    };
    let built_at = at("build", &|c| c.program == "cargo" && c.args[0] == "build");
    let produced = at("producer", &|c| c.program == "bash");
    let scope = at("scope", &|c| c.args == ["flow", "report", "scope"]);
    let peer_check = at("peer check", &|c| c.args.iter().any(|a| a == "--check"));
    assert!(built_at < scope && scope < produced);
    assert!(built_at < peer_check && peer_check < produced);
    let producer = &calls[produced];
    assert_eq!(
        producer.args[..3],
        [
            f.path("genesis/orchestrator/eprfs-produce.sh")
                .display()
                .to_string(),
            f.commit(),
            "true".to_owned()
        ]
    );
    let named: Value = serde_json::from_str(&producer.args[3]).unwrap();
    assert_eq!(named, json!({"cid": release.cid, "bins": release.bins}));
    assert_eq!(producer.cwd.as_deref(), Some(f.tmp.path()));
    let limit = Duration::from_secs(300);
    assert!(producer.timeout < limit, "the checks before it are counted");
    assert!(producer.timeout > limit / 2, "{:?}", producer.timeout);
    let target = f.path("target").display().to_string();
    assert_eq!(producer.env["CARGO_TARGET_DIR"], Some(target));
    let held = f.store.root.join(&release.cid).join("epr");
    assert_eq!(
        producer.env["EPR_PRODUCER_BIN"],
        Some(held.display().to_string())
    );
    assert_eq!(producer_calls(&f), 1);
}

#[test]
fn a_release_the_store_already_held_is_not_offered() {
    // How it came to be stored says nothing of this follow, whatever its `gateRun` is.
    for gate in ["follow", "local-locked-build", "local-gate"] {
        let f = builder();
        let held = hold(&f, &f.commit(), gate);
        let (followed, built, release) = follow_lands(&f);
        assert_eq!(release.cid, held.cid);
        assert_eq!(cargo_build_calls(&f), 1, "the follow compiled nothing");
        assert!(built.is_none());
        assert_not_offered(
            &f,
            &followed,
            None,
            &release,
            "this follow did not build it",
        );
    }
}

#[test]
fn a_producer_of_another_protocol_is_never_run() {
    let f = builder();
    let (followed, built, release) = follow_lands(&f);
    let why = "does not say PRODUCER_PROTOCOL=2";
    for text in [
        "epr artifact put --cross\n",
        // Names its bytes, and takes the offline setting away.
        "epr artifact put --expect-output \"$cid\"\n",
        "# PRODUCER_PROTOCOL=2\n",
        "PRODUCER_PROTOCOL=1\n",
        "PRODUCER_PROTOCOL=20\n",
    ] {
        producer_script(&f, text);
        assert_not_offered(&f, &followed, built.as_ref(), &release, why);
    }
    fs::remove_file(f.path("genesis/orchestrator/eprfs-produce.sh")).unwrap();
    assert_not_offered(&f, &followed, built.as_ref(), &release, why);
}

#[test]
fn an_edited_producer_is_never_run() {
    let f = builder();
    let (followed, built, release) = follow_lands(&f);
    f.state.lock().unwrap().producer_edited = true;
    let why = "genesis/orchestrator is not as bbbb";
    assert_not_offered(&f, &followed, built.as_ref(), &release, why);
}

#[test]
fn an_offer_has_one_limit_for_its_checks_and_its_producer() {
    let secs = Duration::from_secs;
    assert_eq!(offer::time_left(secs(0)), Ok(secs(300)));
    assert_eq!(offer::time_left(secs(299)), Ok(secs(1)));
    for spent in [300, 310] {
        let why = offer::time_left(secs(spent)).unwrap_err();
        assert!(why.contains("of the 300s an offer has"), "{why}");
    }
}

#[test]
fn a_follow_builds_under_the_path_its_producer_names() {
    let path_of = |f: &Fixture| {
        let state = f.state.lock().unwrap();
        let build = |c: &&CommandSpec| c.program == "cargo" && c.args[0] == "build";
        state
            .calls
            .iter()
            .find(build)
            .unwrap()
            .env
            .get("PATH")
            .cloned()
    };
    let f = builder();
    follow_lands(&f);
    assert_eq!(
        path_of(&f),
        None,
        "without the four tools there, PATH stays"
    );

    let f = builder();
    let home = f.path("cargo-home");
    for tool in ["cargo", "rustc", "cc", "ld"] {
        fs::create_dir_all(home.join("bin")).unwrap();
        atomic_bytes(&home.join("bin").join(tool), b"#!/bin/sh\n", 0o755).unwrap();
    }
    let env = |name: &str| (name == "CARGO_HOME").then(|| home.display().to_string());
    f.store
        .follow_declared_with(
            f.tmp.path(),
            None,
            &apply_follow(),
            &FollowBuild::builder(),
            &env,
        )
        .unwrap();
    let fixed = format!("{}/bin:/usr/local/bin:/usr/bin:/bin", home.display());
    assert_eq!(path_of(&f), Some(Some(fixed)));
}

#[test]
fn the_build_slot_is_chosen_once_for_the_build_and_the_offer() {
    let f = builder();
    let asked = std::cell::Cell::new(0);
    let (_, built) = f
        .store
        .follow_declared_with(
            f.tmp.path(),
            None,
            &apply_follow(),
            &FollowBuild::builder(),
            &|name| {
                (name == "CARGO_TARGET_DIR").then(|| {
                    asked.set(asked.get() + 1);
                    f.path("target").display().to_string()
                })
            },
        )
        .unwrap();
    assert_eq!(built.unwrap().target, f.path("target"));
    assert_eq!(asked.get(), 1, "a second answer could name another slot");
}

#[test]
fn a_failed_offer_is_one_line_and_leaves_the_follow_as_it_was() {
    let skipped =
        "[gate] epr producer put skipped (put epr refused: unrecorded; gate remains green)";
    let offered = format!("[gate] {}\n", produced());
    for (answer, expected) in [
        (
            producer_says(true, skipped, ""),
            "epr producer put skipped (put epr refused: unrecorded)",
        ),
        (producer_says(true, "", "\nboom\nmore"), "no outcome: boom"),
        (producer_says(true, "", ""), "it said nothing on stderr"),
        // A producer that fails offered nothing, whatever it printed first.
        (
            producer_says(false, &offered, "boom"),
            "eprfs-produce.sh failed: boom",
        ),
        (producer_says(false, "", ""), "it said nothing on stderr"),
        (
            None,
            "including pipe drain; a put already started may still finish",
        ),
    ] {
        let f = builder();
        f.state.lock().unwrap().producer = answer;
        let (followed, built, release) = follow_lands(&f);
        let line = offer(&f, &followed, built.as_ref()).unwrap();
        assert!(line.contains(expected), "{line}");
        assert!(!line.contains("(crosses)"), "{line}");
        assert_eq!(line.lines().count(), 1, "{line}");
        assert_eq!(producer_calls(&f), 1);
        assert_eq!(f.store.head("current"), Some(release.cid));
    }
}

#[test]
fn an_outcome_line_is_passed_on_bounded_and_without_credentials() {
    let f = builder();
    let said = format!(
        "[gate] epr producer put skipped (https://user:hunter2@registry.invalid/ {})",
        "x".repeat(1000)
    );
    f.state.lock().unwrap().producer = producer_says(true, &said, "");
    let (followed, built, _) = follow_lands(&f);
    let line = offer(&f, &followed, built.as_ref()).unwrap();
    assert!(line.starts_with("epr producer put skipped ("), "{line}");
    assert!(!line.contains("hunter2"), "{line}");
    assert!(line.chars().count() <= 320, "{line}");
}

#[test]
fn a_follow_that_lands_nothing_offers_nothing() {
    let f = builder();
    f.state.lock().unwrap().health_fail = true;
    follow(&f).unwrap_err();
    assert_eq!(cargo_build_calls(&f), 1, "it built before the health check");
    assert_eq!(offer(&f, &Value::Null, None), None);

    // The next follow lands that build from the store, so it is not one it made.
    f.state.lock().unwrap().health_fail = false;
    let (followed, built, release) = follow_lands(&f);
    assert_not_offered(
        &f,
        &followed,
        built.as_ref(),
        &release,
        "this follow did not build it",
    );

    let (again, built) = follow(&f).unwrap();
    assert_eq!(again["attempt"]["outcome"], "unchanged");
    assert_eq!(offer(&f, &again, built.as_ref()), None);
    assert_eq!(producer_calls(&f), 0);
}

#[test]
fn only_a_commit_on_origin_dev_is_offered() {
    let f = builder();
    // epr lands from a local dev branch too; that is no shared commit.
    f.state.lock().unwrap().published_ref = Some("refs/heads/dev".into());
    let (followed, built, release) = follow_lands(&f);
    assert_not_offered(&f, &followed, built.as_ref(), &release, "not on origin/dev");
}

#[test]
fn a_release_drawn_from_a_sibling_is_never_offered_as_this_devices_build() {
    let sibling = "sibling:did:key:z6MkBuilder";
    let why = format!("drawn from a sibling ({sibling})");
    // Held for this commit: the follow builds nothing.
    let f = builder();
    hold(&f, &f.commit(), sibling);
    let (followed, built, release) = follow_lands(&f);
    assert!(built.is_none());
    assert_not_offered(&f, &followed, None, &release, &why);

    // The same bytes as this follow's own build, supplied before it for another commit.
    let f = builder();
    hold(&f, &"c".repeat(40), sibling);
    let (followed, built, release) = follow_lands(&f);
    assert!(built.is_some());
    assert_not_offered(&f, &followed, built.as_ref(), &release, &why);

    // And supplied after it landed.
    let f = builder();
    let (followed, built, release) = follow_lands(&f);
    hold(&f, &f.commit(), sibling);
    assert_not_offered(&f, &followed, built.as_ref(), &release, &why);
}

#[test]
fn a_follow_offers_no_tool_but_epr() {
    let ark = ark_fixture(&"b".repeat(40), &"c".repeat(40));
    let release = hold(&ark, &"c".repeat(40), "follow");
    let built = FollowBuilt {
        cid: release.cid.clone(),
        target: ark.path("target"),
    };
    let followed = json!({"attempt": {"outcome": "landed", "head": release.cid}});
    assert_not_offered(
        &ark,
        &followed,
        Some(&built),
        &release,
        "a follow offers only epr",
    );
}

#[test]
fn what_changed_since_the_landing_is_not_offered() {
    let f = builder();
    let (followed, built, release) = follow_lands(&f);
    let built = built.as_ref();
    f.state.lock().unwrap().dirty = true;
    assert_not_offered(&f, &followed, built, &release, "no longer a clean");
    f.state.lock().unwrap().dirty = false;

    let landed = f.commit();
    f.state.lock().unwrap().head = "d".repeat(40);
    assert_not_offered(&f, &followed, built, &release, "no longer a clean");
    f.state.lock().unwrap().head = landed;

    let other = FollowBuilt {
        cid: "another release".into(),
        target: f.path("target"),
    };
    let why = "this follow did not build it";
    assert_not_offered(&f, &followed, Some(&other), &release, why);

    let slot = f.path("target/debug/epr");
    atomic_bytes(&slot, b"#!/bin/sh\n# another build\n", 0o755).unwrap();
    assert_not_offered(
        &f,
        &followed,
        built,
        &release,
        "no longer holds these bytes",
    );

    let other = f.release("landed-meanwhile");
    f.head(&other);
    assert_not_offered(
        &f,
        &followed,
        built,
        &release,
        "no longer this device's head",
    );
}
