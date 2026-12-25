// Python parity table: each row names the native test replacing that Python function.
// Installation/guard cases exercise the native installation boundary; fail-open hook cases
// also retain Python adapter tests. Launcher implementation changes from Python to native.
// test_session_key_uses_nearest_claude_ancestor_and_starttime -> test_session_key_uses_nearest_claude_ancestor_and_starttime
// test_session_key_falls_back_to_declared_environment -> test_session_key_falls_back_to_declared_environment
// test_resolution_order_is_candidate_explicit_session_then_current -> test_resolution_order_is_candidate_explicit_session_then_current
// test_exec_resolution_checks_executable_without_hashing -> test_exec_resolution_checks_executable_without_hashing
// test_client_reports_the_resolved_executable_cid_without_spawning -> test_client_reports_the_resolved_executable_cid_without_spawning
// test_client_uses_the_shared_bin_store_override -> test_client_uses_the_shared_bin_store_override
// test_launcher_ignores_an_unrelated_malformed_registry_entry -> test_launcher_ignores_an_unrelated_malformed_registry_entry
// test_launcher_alias_is_refused -> test_launcher_alias_is_refused
// test_launcher_executes_the_python_resolver -> test_launcher_executes_the_python_resolver
// test_every_stored_exec_refreshes_the_usage_lease -> test_every_stored_exec_refreshes_the_usage_lease
// test_atomic_pin_creation_recovers_an_empty_pin -> test_atomic_pin_creation_recovers_an_empty_pin
// test_two_launcher_processes_publish_one_complete_pin -> test_two_launcher_processes_publish_one_complete_pin
// test_ingest_hashes_staged_bytes_and_publishes_read_only -> test_ingest_hashes_staged_bytes_and_publishes_read_only
// test_bootstrap_repairs_a_damaged_existing_artifact_from_verified_staging -> test_bootstrap_repairs_a_damaged_existing_artifact_from_verified_staging
// test_land_updates_heads_under_lock -> test_land_updates_heads_under_lock
// test_reingest_preserves_primary_provenance_and_appends_sources -> test_reingest_preserves_primary_provenance_and_appends_sources
// test_land_ancestry_uses_current_json_not_mutable_ingest_provenance -> test_land_ancestry_uses_current_json_not_mutable_ingest_provenance
// test_health_runs_outside_lock_and_checkout_is_revalidated_afterward -> test_health_runs_outside_lock_and_checkout_is_revalidated_afterward
// test_land_refuses_when_current_moves_during_health -> test_land_refuses_when_current_moves_during_health
// test_land_refuses_failed_health_without_moving_current -> test_land_refuses_failed_health_without_moving_current
// test_land_checks_record_head_and_checkout_cleanliness -> test_land_checks_record_head_and_checkout_cleanliness
// test_land_requires_descent_unless_revert -> test_land_requires_descent_unless_revert
// test_gc_holds_lock_and_keeps_heads_live_pins_and_grace -> test_gc_holds_lock_and_keeps_heads_live_pins_and_grace
// test_gc_keeps_an_old_artifact_used_within_fourteen_days -> test_gc_keeps_an_old_artifact_used_within_fourteen_days
// test_exec_pin_lock_timeout_falls_back_to_current_with_one_warning -> test_exec_pin_lock_timeout_falls_back_to_current_with_one_warning
// test_other_lock_waits_refuse_with_a_clear_bound -> test_other_lock_waits_refuse_with_a_clear_bound
// test_bootstrap_environment_uses_gate_toolchain_and_resource_caps -> test_bootstrap_environment_uses_gate_toolchain_and_resource_caps
// test_headless_bootstrap_resumes_an_existing_candidate -> test_headless_bootstrap_resumes_an_existing_candidate
// test_guard_installs_only_after_a_verified_head_into_persistent_device_bin -> test_guard_installs_only_after_a_verified_head_into_persistent_device_bin
// test_guard_uses_the_shared_bin_store_override -> test_guard_uses_the_shared_bin_store_override
// test_guard_registry_initialization_failure_is_fail_open -> test_guard_registry_initialization_failure_is_fail_open
// test_guard_expands_relative_install_paths_to_absolute -> test_guard_expands_relative_install_paths_to_absolute
// test_guard_restores_previous_link_when_installed_verification_fails -> test_guard_restores_previous_link_when_installed_verification_fails
// test_guard_leaves_existing_path_entry_untouched_when_bootstrap_refuses -> test_guard_leaves_existing_path_entry_untouched_when_bootstrap_refuses
// test_cleanliness_is_judged_over_epr_sources_not_hook_ledgers -> test_cleanliness_is_judged_over_epr_sources_not_hook_ledgers
// test_source_paths_fall_back_to_the_whole_tree_without_a_cargo_answer -> test_source_paths_fall_back_to_the_whole_tree_without_a_cargo_answer
// test_source_paths_resolve_only_the_host_platform -> test_source_paths_resolve_only_the_host_platform (ported from ec89ad25e)
// test_shadows_lists_every_epr_reached_before_the_launcher -> test_shadows_lists_every_epr_reached_before_the_launcher
// test_guard_keeps_a_hand_installed_binary_and_repoints_stale_shadows -> test_guard_keeps_a_hand_installed_binary_and_repoints_stale_shadows
// test_guard_preserves_distinct_plain_alias_bytes_as_separate_candidates -> test_guard_preserves_distinct_plain_alias_bytes_as_separate_candidates
// test_follow_adopts_a_newer_published_dev_commit_the_checkout_holds -> test_follow_adopts_a_newer_published_dev_commit_the_checkout_holds
// test_follow_leaves_the_head_for_an_unpublished_or_unchanged_checkout -> test_follow_leaves_the_head_for_an_unpublished_or_unchanged_checkout
// test_follow_does_nothing_when_epr_sources_did_not_change -> test_follow_does_nothing_when_epr_sources_did_not_change
// test_brit_multibin_ingest_uses_canonical_sums_rcid -> test_brit_multibin_ingest_uses_canonical_sums_rcid
// test_rakia_alias_execs_brit_with_rakia_as_argv_zero -> test_rakia_alias_execs_brit_with_rakia_as_argv_zero
// test_session_pins_are_scoped_per_tool -> test_session_pins_are_scoped_per_tool
// test_brit_follow_refuses_unpublished_head -> test_brit_follow_refuses_unpublished_head
// test_direct_brit_land_requires_witnessed_success_before_health -> test_direct_brit_land_requires_witnessed_success_before_health
// test_brit_follow_refuses_unreachable_or_red_attestation_for_every_candidate_source -> test_brit_follow_refuses_unreachable_or_red_attestation_for_every_candidate_source
// test_brit_follow_refuses_a_pin_that_does_not_descend -> test_brit_follow_refuses_a_pin_that_does_not_descend
// test_brit_follow_adopts_verified_fake_release -> test_brit_follow_adopts_verified_fake_release
// test_brit_follow_names_both_cures_when_no_bytes_source_exists -> test_brit_follow_names_both_cures_when_no_bytes_source_exists
// test_brit_headless_bootstrap_requires_attestation_and_uses_the_same_release_source -> test_brit_headless_bootstrap_requires_attestation_and_uses_the_same_release_source
// test_the_brit_registry_credential_prefers_the_cargo_token_then_npm_token -> test_the_brit_registry_credential_prefers_the_cargo_token_then_npm_token
// test_a_daemon_follows_the_device_head_not_the_launching_session -> test_a_daemon_follows_the_device_head_not_the_launching_session
// test_a_daemon_lease_is_owned_by_the_daemon_process -> test_a_daemon_lease_is_owned_by_the_daemon_process

use super::files::*;
use super::*;
use crate::session::{SessionIdentity, Source};
use serde_json::json;
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, UNIX_EPOCH},
};

#[derive(Default)]
struct State {
    head: String,
    dirty: bool,
    descended: bool,
    published: bool,
    published_ref: Option<String>,
    pool_fail: bool,
    unchanged: bool,
    health_fail: bool,
    health_bad: Option<String>,
    health_dirty: bool,
    health_move: Option<String>,
    peer_check_fail: bool,
    peer_check_not_device: bool,
    peer_check_unsupported: bool,
    verdict: Option<Value>,
    judge_calls: usize,
    calls: Vec<CommandSpec>,
    install_fail: bool,
    metadata: Option<Value>,
    download: Option<PathBuf>,
    distances: BTreeMap<String, u64>,
    /// `cargo build` runs out of its bound, as `SystemRunner` reports it.
    build_timeout: bool,
    /// `cargo build` writes the epr release fixture and succeeds.
    build_success: bool,
    /// What the producer (`bash eprfs-produce.sh`) answers; None runs out of its bound.
    producer: Option<CommandOutput>,
    /// Somebody edits the tool's sources while `cargo build` runs.
    edited_in_build: bool,
    identity_spawn_errno: Option<i32>,
    identity_spawn_failures: usize,
    /// Checkouts whose `git status` reads dirty, whatever `dirty` says of the rest.
    dirty_in: Vec<PathBuf>,
    /// A release another session lands while this follow reads R's status (after its head read).
    status_move: Option<String>,
    /// The commit that last changed the tool's declared sources, by the revision asked.
    last_change: BTreeMap<String, String>,
}
struct Fake {
    state: Arc<Mutex<State>>,
    root: PathBuf,
    tool: String,
}
impl Runner for Fake {
    fn run(&self, c: &CommandSpec) -> Result<CommandOutput> {
        let mut s = self.state.lock().unwrap();
        s.calls.push(c.clone());
        let mut out = String::new();
        let mut err = String::new();
        let mut success = true;
        if c.program == "git" {
            let a = &c.args[..];
            match a.first().map(String::as_str).unwrap_or("") {
                "rev-parse" => {
                    out = if a[1] == "--show-toplevel" {
                        self.root.display().to_string()
                    } else {
                        s.head.clone()
                    }
                }
                "status" => {
                    if let Some(cid) = s.status_move.take() {
                        let store = self.root.join("store");
                        atomic_link(&store.join("current"), Path::new(&cid)).unwrap();
                        atomic_json(
                            &store.join("current.json"),
                            &json!({"cid": cid, "commit": s.head}),
                        )
                        .unwrap();
                    }
                    let dirty_here = c.cwd.as_ref().is_some_and(|cwd| s.dirty_in.contains(cwd));
                    out = if s.dirty || dirty_here {
                        " M src/lib.rs".into()
                    } else {
                        String::new()
                    }
                }
                "log" => match s.last_change.get(&a[3]) {
                    Some(commit) => out.clone_from(commit),
                    None => success = false,
                },
                "ls-tree" => out = format!("160000 commit {}\telohim/brit", s.head),
                "merge-base" => {
                    success = if a.last().unwrap().starts_with("refs/") {
                        s.published && s.published_ref.as_ref().is_none_or(|r| Some(r) == a.last())
                    } else {
                        s.descended
                    }
                }
                "rev-list" => out = s.distances.get(&a[2]).copied().unwrap_or(0).to_string(),
                "diff" => success = s.unchanged,
                "cat-file" | "worktree" => {}
                _ => success = false,
            }
        } else if c.program.ends_with("/cargo-pool") && c.args == ["key"] {
            if !s.pool_fail {
                out = format!("slot_dev={}\n", self.root.join("target").display());
            }
        } else if c.program == "gh" && c.args.starts_with(&["release".into(), "download".into()]) {
            if let Some(source) = &s.download {
                let index = c
                    .args
                    .iter()
                    .position(|arg| arg == "--dir")
                    .expect("download directory");
                let destination = Path::new(&c.args[index + 1]);
                for entry in fs::read_dir(source)? {
                    let entry = entry?;
                    fs::copy(entry.path(), destination.join(entry.file_name()))?;
                }
            } else {
                success = false;
            }
        } else if c.program == "rustc" {
            out = "rustc 1.96.1\nhost: x86_64-unknown-linux-gnu\n".into();
        } else if c.program == "cargo" {
            if c.args[0] == "metadata" {
                if !c.args.iter().any(|a| a == "--filter-platform") {
                    // An unfiltered offline resolve needs every platform's crates and fails.
                    success = false;
                } else if let Some(m) = &s.metadata {
                    out = m.to_string();
                } else {
                    success = false;
                }
            } else if c.args[0] == "build" {
                if s.build_timeout {
                    return Err(Refusal::new(
                        "command-timeout",
                        format!(
                            "cargo exceeded {}ms including pipe drain",
                            c.timeout.as_millis()
                        ),
                    ));
                }
                s.dirty |= s.edited_in_build;
                if s.build_success {
                    let debug = self.root.join("target/debug");
                    fs::create_dir_all(&debug)?;
                    for bin in ["epr", "bin-launch"] {
                        atomic_bytes(
                            &debug.join(bin),
                            format!("#!/bin/sh\n# built {bin}\n").as_bytes(),
                            0o755,
                        )?;
                    }
                    if let Some(Some(commit)) = c.env.get("ARK_SOURCE_COMMIT") {
                        atomic_bytes(&debug.join("ark"), &ark_script(commit), 0o755)?;
                    }
                } else {
                    success = false;
                }
            } else {
                success = false;
            }
        } else if c.program == "bash" {
            let Some(answer) = s.producer.clone() else {
                return Err(Refusal::new(
                    "command-timeout",
                    format!(
                        "bash exceeded {}ms including pipe drain",
                        c.timeout.as_millis()
                    ),
                ));
            };
            return Ok(answer);
        } else if c.program == "node" {
            s.judge_calls += 1;
            out = s
                .verdict
                .clone()
                .unwrap_or(json!({"outcome":"pass","tier":"witnessed","conclusion":"success"}))
                .to_string();
        } else if c
            .args
            .starts_with(&["peer".into(), "serve".into(), "--check".into()])
        {
            if s.peer_check_unsupported {
                success = false;
                err = "epr peer: invalid arguments: unknown peer argument `--check`".into();
            } else if s.peer_check_not_device {
                success = false;
                out =
                    json!({"ok":false,"kind":"not-a-device","reason":"no device key"}).to_string();
            } else if s.peer_check_fail {
                success = false;
                err = "epr peer: peer-key-mismatch".into();
            }
        } else if c.args == ["flow", "report", "scope"] {
            let lock = Lock::acquire(&self.root.join("store"), Duration::from_millis(20)).unwrap();
            drop(lock);
            if s.health_dirty {
                s.dirty = true;
            }
            if let Some(cid) = s.health_move.take() {
                atomic_link(&self.root.join("store/current"), Path::new(&cid)).unwrap();
                atomic_json(
                    &self.root.join("store/current.json"),
                    &json!({"cid":cid,"commit":s.head}),
                )
                .unwrap();
            }
            success = !s.health_fail
                && !s
                    .health_bad
                    .as_ref()
                    .is_some_and(|cid| c.program.contains(cid));
        } else if c.args == ["--version"] {
            // The retired Python-era shim execs a store script beside it; staged elsewhere
            // for adoption it finds none and fails, as on a real device.
            if fs::read(&c.program).is_ok_and(|b| b.windows(12).any(|w| w == b"epr_store.py")) {
                success = false;
            } else if c.program.contains("cargo-bin") {
                success = !s.install_fail;
            } else if self.tool == "brit" {
                out = format!("brit fixture\nsource HEAD: {}\n", s.head);
            } else if self.tool == "ark" {
                out = fs::read_to_string(&c.program)?;
            } else {
                out=json!({"id":"elohim-epr-cli","version":"fixture","cid":file_cid(Path::new(&c.program))?}).to_string();
            }
        } else {
            success = false;
        }
        Ok(CommandOutput {
            success,
            stdout: out,
            stderr: err,
        })
    }

    fn run_with_spawn_error(
        &self,
        c: &CommandSpec,
    ) -> std::result::Result<CommandOutput, CommandError> {
        if c.args == ["--version"] {
            let errno = {
                let mut state = self.state.lock().unwrap();
                if state.identity_spawn_failures > 0 {
                    state.identity_spawn_failures -= 1;
                    state.calls.push(c.clone());
                    state.identity_spawn_errno
                } else {
                    None
                }
            };
            if let Some(errno) = errno {
                return Err(CommandError::spawn(
                    &c.program,
                    std::io::Error::from_raw_os_error(errno),
                ));
            }
        }
        self.run(c).map_err(CommandError::from)
    }
}
/// An ark that answers `--version` as the real one does: its version, then its source commit.
fn ark_script(commit: &str) -> Vec<u8> {
    format!("ark 0.0.0\nsource HEAD: {commit}\n").into_bytes()
}
struct Fixture {
    tmp: tempfile::TempDir,
    store: Store,
    state: Arc<Mutex<State>>,
    registry: Registry,
}
impl Fixture {
    fn new(tool: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let mut registry =
            crate::manifest_store::registry(&crate::manifest_store::workspace_base().unwrap())
                .unwrap();
        // These parity cases exercise the historical one-file epr fixture. The separate
        // manifest contract suite covers the new epr + bin-launch release.
        registry.tools.get_mut("epr").unwrap()["bins"] = json!(["epr"]);
        let state = Arc::new(Mutex::new(State {
            head: "a".repeat(40),
            descended: true,
            published: true,
            ..Default::default()
        }));
        let runner = Arc::new(Fake {
            root: tmp.path().into(),
            state: state.clone(),
            tool: tool.into(),
        });
        let store = Store::new(tmp.path().join("store"), tool, &registry)
            .unwrap()
            .with_runner(runner);
        Self {
            tmp,
            store,
            state,
            registry,
        }
    }
    fn path(&self, p: &str) -> PathBuf {
        self.tmp.path().join(p)
    }
    fn commit(&self) -> String {
        self.state.lock().unwrap().head.clone()
    }
    fn release(&self, label: &str) -> Release {
        let source = self.path(label);
        fs::create_dir_all(&source).unwrap();
        let mut sums = BTreeMap::new();
        for name in &self.store.config.bins {
            atomic_bytes(
                &source.join(name),
                format!("#!/bin/sh\n# {label} {name}\nexit 0\n").as_bytes(),
                0o755,
            )
            .unwrap();
            sums.insert(name.clone(), file_cid(&source.join(name)).unwrap());
        }
        for (a, t) in &self.store.config.aliases {
            sums.insert(a.clone(), sums[t].clone());
        }
        atomic_bytes(
            &source.join("sums.cbor"),
            &sums_manifest(&sums).unwrap(),
            0o444,
        )
        .unwrap();
        let record = self
            .store
            .ingest(
                &source,
                &IngestOptions {
                    source_commit: Some(self.commit()),
                    tree_clean: Some(true),
                    gate_run: Some("test".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        atomic_json(&source.join("release.json"), &record).unwrap();
        record
    }
    fn head(&self, r: &Release) {
        atomic_link(&self.store.root.join("current"), Path::new(&r.cid)).unwrap();
        atomic_json(
            &self.store.root.join("current.json"),
            &json!({"cid":r.cid,"commit":self.commit()}),
        )
        .unwrap();
    }
    fn land(&self, r: &Release) -> Result<Release> {
        self.store
            .land(&r.cid, &self.commit(), self.tmp.path(), Transition::Forward)
    }
    fn land_expected(&self, r: &Release, expected: Option<&str>) -> Result<Release> {
        self.store.land_expected(
            &r.cid,
            &self.commit(),
            self.tmp.path(),
            Transition::Forward,
            expected,
        )
    }
    fn install(&self) -> Result<Value> {
        atomic_bytes(&self.path("native"), b"#!/bin/sh\nexit 0\n", 0o755).unwrap();
        crate::manifest_store::write_registry(&self.path("bin/bin-tools.json"), &self.registry)
            .unwrap();
        self.store.install_launcher(
            &self.path("native"),
            &self.path("cargo-bin"),
            &self.registry,
            self.tmp.path(),
        )
    }
}
fn identity(key: &str) -> SessionIdentity {
    SessionIdentity {
        runtime: "declared".into(),
        session: Some(key.into()),
        owner_pid: None,
        owner_start_time: None,
        source: Source::Declared,
    }
}
fn proc_entry(root: &Path, pid: u32, parent: u32, comm: &str, start: u64) {
    let mut fields = vec!["0".to_owned(); 20];
    fields[0] = "S".into();
    fields[1] = parent.to_string();
    fields[19] = start.to_string();
    atomic_bytes(&root.join(pid.to_string()).join("environ"), b"", 0o644).unwrap();
    atomic_bytes(
        &root.join(pid.to_string()).join("stat"),
        format!("{pid} ({comm}) {}", fields.join(" ")).as_bytes(),
        0o644,
    )
    .unwrap();
}
fn age(f: &Fixture, r: &Release, at: &str) {
    let mut r = r.clone();
    r.provenance.ingested_at = at.into();
    for source in &mut r.sources {
        source.ingested_at = at.into();
    }
    f.store.save(&r).unwrap();
}
fn adoption_events(f: &Fixture, cid: &str) -> Vec<Value> {
    fs::read_to_string(f.store.root.join(cid).join("adoptions.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
#[test]
fn test_session_key_uses_nearest_claude_ancestor_and_starttime() {
    let t = tempfile::tempdir().unwrap();
    proc_entry(t.path(), 400, 300, "rust", 40);
    proc_entry(t.path(), 300, 200, "bash", 30);
    proc_entry(t.path(), 200, 100, "claude", 20);
    proc_entry(t.path(), 100, 1, "claude", 10);
    let registry = serde_json::from_str(
        r#"{"runtimes":[{"id":"claude","comm":["claude"],"sessionEnv":["NATIVE"]}]}"#,
    )
    .unwrap();
    let i = crate::session::resolve_with(
        &|k| (k == "NATIVE").then(|| "native".into()),
        t.path(),
        400,
        &registry,
    );
    assert_eq!(
        (i.session.as_deref(), i.owner_pid, i.owner_start_time),
        (Some("native"), Some(200), Some(20))
    );
}
#[test]
fn test_session_key_falls_back_to_declared_environment() {
    let i = crate::session::resolve_with(
        &|k| (k == "ELOHIM_SESSION_ID").then(|| "declared".into()),
        Path::new("/absent"),
        1,
        &Default::default(),
    );
    assert_eq!(i.session.as_deref(), Some("declared"));
    assert_eq!(i.source, Source::Declared);
}
#[test]
fn test_resolution_order_is_candidate_explicit_session_then_current() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    let b = f.release("b");
    f.head(&a);
    f.store.pin(&identity("s"), None, false, None).unwrap();
    f.head(&b);
    let env = |k: &str| match k {
        "EPR_BIN" => Some(f.path("a/epr").display().to_string()),
        "EPR_PIN_CID" => Some(b.cid.clone()),
        _ => None,
    };
    assert_eq!(
        f.store
            .resolve(None, Some(&identity("s")), &env, false)
            .unwrap()
            .source,
        "candidate"
    );
    assert_eq!(
        f.store
            .resolve(
                None,
                Some(&identity("s")),
                &|k| (k == "EPR_PIN_CID").then(|| b.cid.clone()),
                false
            )
            .unwrap()
            .source,
        "explicit-pin"
    );
    assert_eq!(
        f.store
            .resolve(None, Some(&identity("s")), &|_| None, false)
            .unwrap()
            .cid,
        Some(a.cid)
    );
    assert_eq!(
        f.store.resolve(None, None, &|_| None, false).unwrap().cid,
        Some(b.cid)
    );
}
#[test]
fn test_exec_resolution_checks_executable_without_hashing() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    atomic_bytes(
        &f.store.root.join(&r.cid).join("epr"),
        b"changed bytes",
        0o111,
    )
    .unwrap();
    assert!(!f.store.verified(&r.cid));
    assert_eq!(
        f.store.resolve(None, None, &|_| None, true).unwrap().cid,
        Some(r.cid)
    );
    assert!(f
        .store
        .resolve(
            None,
            None,
            &|k| (k == "EPR_BIN").then(|| f.path("a/epr").display().to_string()),
            true
        )
        .unwrap()
        .cid
        .is_none());
}
#[test]
fn test_client_reports_the_resolved_executable_cid_without_spawning() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    f.state.lock().unwrap().calls.clear();
    let s = f
        .store
        .status(&identity("s"), None, false, &|_| None)
        .unwrap();
    assert_eq!(s.resolved_cid, Some(r.cid));
    assert!(f.state.lock().unwrap().calls.is_empty());
}
#[test]
fn test_client_uses_the_shared_bin_store_override() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    let s = f
        .store
        .status(&identity("s"), None, false, &|_| None)
        .unwrap();
    assert_eq!(s.store, f.store.root);
    assert!(s.resolved.unwrap().starts_with(f.store.root()));
}
#[test]
fn test_launcher_ignores_an_unrelated_malformed_registry_entry() {
    let r: Registry = serde_json::from_value(
        json!({"version":1,"tools":{"epr":{"bins":["epr"]},"brit":{"bins":"brit"}}}),
    )
    .unwrap();
    assert_eq!(
        r.invoked(Path::new("/x/epr")).unwrap(),
        ("epr".into(), "epr".into())
    );
}
#[test]
fn test_launcher_alias_is_refused() {
    let f = Fixture::new("epr");
    atomic_bytes(&f.path("bin/bin-launch"), b"launcher", 0o755).unwrap();
    symlink(f.path("bin/bin-launch"), f.path("candidate")).unwrap();
    assert_eq!(
        f.store
            .resolve(
                None,
                None,
                &|k| (k == "EPR_BIN").then(|| f.path("candidate").display().to_string()),
                true
            )
            .unwrap_err()
            .kind,
        "launcher-alias"
    );
}
#[test]
fn test_launcher_executes_the_python_resolver() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    let resolved = f.store.resolve(None, None, &|_| None, true).unwrap();
    assert_eq!(resolved.path, f.store.root.join(r.cid).join("epr"));
    assert!(!resolved.path.ends_with("bin-launch"));
}
#[test]
fn test_every_stored_exec_refreshes_the_usage_lease() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    for mode in 0..3 {
        let env = |k: &str| (mode == 1 && k == "EPR_PIN_CID").then(|| r.cid.clone());
        let id = identity("s");
        let resolved = f
            .store
            .resolve(None, (mode == 2).then_some(&id), &env, true)
            .unwrap();
        f.store
            .touch_used(resolved.cid.as_deref().unwrap())
            .unwrap();
        assert!(f.store.root.join(&r.cid).join(".used").exists());
    }
}
#[test]
fn test_atomic_pin_creation_recovers_an_empty_pin() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    atomic_bytes(&f.store.root.join("sessions/s"), b"", 0o600).unwrap();
    assert_eq!(
        f.store.pin(&identity("s"), None, false, None).unwrap().cid,
        r.cid
    );
    let v: Value = read_json(&f.store.root.join("sessions/s")).unwrap();
    assert!(v["cid"].is_string());
}
#[test]
fn an_explicit_pin_switches_verified_bytes_while_automatic_resolution_stays_pinned() {
    let f = Fixture::new("epr");
    let old = f.release("old");
    let new = f.release("new");
    f.head(&old);
    f.store
        .pin(&identity("session"), None, false, None)
        .unwrap();
    f.head(&new);
    assert_eq!(
        f.store
            .pin(&identity("session"), None, false, None)
            .unwrap()
            .cid,
        old.cid
    );
    assert_eq!(
        f.store
            .pin(&identity("session"), Some(&new.cid), false, None)
            .unwrap()
            .cid,
        new.cid
    );
    assert_eq!(
        f.store
            .pin(&identity("session"), None, false, None)
            .unwrap()
            .cid,
        new.cid
    );
    let tampered = f.store.root.join(&old.cid).join("epr");
    fs::set_permissions(&tampered, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(tampered, b"tampered").unwrap();
    assert!(f
        .store
        .pin(&identity("session"), Some(&old.cid), false, None)
        .is_err());
    assert_eq!(
        f.store
            .pin(&identity("session"), None, false, None)
            .unwrap()
            .cid,
        new.cid
    );
}
#[test]
fn test_two_launcher_processes_publish_one_complete_pin() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let s = f.store.clone();
            std::thread::spawn(move || s.pin(&identity("same"), None, false, None).unwrap().cid)
        })
        .collect();
    for worker in workers {
        assert_eq!(worker.join().unwrap(), r.cid);
    }
    let pin: Pin = read_json(&f.store.root.join("sessions/same")).unwrap();
    assert_eq!(pin.cid, r.cid);
}
#[test]
fn test_ingest_hashes_staged_bytes_and_publishes_read_only() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    let source = f.path("a/epr");
    fs::write(source, b"changed after staging").unwrap();
    let path = f.store.root.join(&r.cid).join("epr");
    assert_eq!(file_cid(&path).unwrap(), r.cid);
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o222, 0);
    assert!(children(&f.store.root).iter().all(|p| !p
        .file_name()
        .unwrap()
        .to_string_lossy()
        .contains("staging")));
}
#[test]
fn test_bootstrap_repairs_a_damaged_existing_artifact_from_verified_staging() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    atomic_bytes(&f.store.root.join(&r.cid).join("epr"), b"damaged", 0o755).unwrap();
    let repaired = f.store.bootstrap(f.tmp.path(), Some(&f.path("a"))).unwrap();
    assert_eq!(repaired.cid, r.cid);
    assert!(f.store.verified(&r.cid));
}
#[test]
fn test_land_updates_heads_under_lock() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    let b = f.release("b");
    f.land(&a).unwrap();
    f.land(&b).unwrap();
    assert_eq!(f.store.head("previous"), Some(a.cid));
    assert_eq!(f.store.head("current"), Some(b.cid.clone()));
    let v: Value = read_json(&f.store.root.join("current.json")).unwrap();
    assert_eq!(v["cid"], b.cid);
    assert_eq!(v["commit"], f.commit());
}

#[test]
fn forward_refuses_a_non_descendant_and_lineage_rebase_records_the_truthful_prior() {
    let f = Fixture::new("epr");
    let old_commit = f.commit();
    let old = f.release("old-lineage");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = f.release("rebased-lineage");
    f.state.lock().unwrap().descended = false;

    let error = f
        .store
        .land_expected(
            &candidate.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::Forward,
            Some(&old.cid),
        )
        .unwrap_err();
    assert_eq!(error.kind, "non-descendant");

    let landed = f
        .store
        .land_expected(
            &candidate.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::RebaseLineage {
                reason: "the published branch was rebased".into(),
            },
            Some(&old.cid),
        )
        .unwrap();

    assert_eq!(landed.ring, "lineage-rebased");
    assert_eq!(
        landed.extra["rebasedFrom"],
        json!({"cid":old.cid,"commit":old_commit})
    );
    assert_eq!(
        landed.extra["rebaseReason"],
        "the published branch was rebased"
    );
    assert_eq!(f.store.head("current"), Some(candidate.cid.clone()));
    assert_eq!(f.store.head("previous"), Some(old.cid.clone()));
    let current: Value = read_json(&f.store.root.join("current.json")).unwrap();
    assert_eq!(current["previous"], old.cid);
}

#[test]
fn lineage_rebase_refuses_an_ordinary_descendant() {
    let f = Fixture::new("epr");
    let old = f.release("old-lineage");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = f.release("descendant");
    f.state.lock().unwrap().descended = true;
    let before = landing_state(&f);

    let error = f
        .store
        .land_expected(
            &candidate.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::RebaseLineage {
                reason: "no break here".into(),
            },
            Some(&old.cid),
        )
        .unwrap_err();
    assert_eq!(error.kind, "rebase-not-needed");
    assert_eq!(landing_state(&f), before);
}

#[test]
fn a_later_revert_does_not_keep_an_earlier_rebase_description() {
    let f = Fixture::new("epr");
    let first = f.release("first-lineage");
    f.land(&first).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let rebased = f.release("rebased-lineage");
    f.state.lock().unwrap().descended = false;
    f.store
        .land_expected(
            &rebased.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::RebaseLineage {
                reason: "the published branch was rebased".into(),
            },
            Some(&first.cid),
        )
        .unwrap();
    f.state.lock().unwrap().head = "c".repeat(40);
    let next = f.release("next-lineage");
    f.state.lock().unwrap().descended = true;
    f.store
        .land_expected(
            &next.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::Forward,
            Some(&rebased.cid),
        )
        .unwrap();

    f.state.lock().unwrap().head = "b".repeat(40);
    let back = f
        .store
        .land_expected(
            &rebased.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::Revert,
            Some(&next.cid),
        )
        .unwrap();
    assert_eq!(back.ring, "reverted");
    assert!(!back.extra.contains_key("rebasedFrom"));
    assert!(!back.extra.contains_key("rebaseReason"));
}

fn rebase(reason: &str) -> Transition {
    Transition::RebaseLineage {
        reason: reason.into(),
    }
}

/// Everything a refused landing must leave untouched: the whole `current.json` (commit, ring and
/// rebase fields, not only the CID) and both heads. A CID comparison alone cannot see the
/// commit-only movement a lineage rebase makes.
fn landing_state(f: &Fixture) -> (Option<Value>, Option<String>, Option<String>) {
    (
        read_json(&f.store.root.join("current.json")),
        f.store.head("current"),
        f.store.head("previous"),
    )
}

#[test]
fn lineage_rebase_moves_identical_bytes_onto_a_new_lineage_commit() {
    let f = Fixture::new("epr");
    let old_commit = f.commit();
    let same = f.release("same-bytes");
    f.land(&same).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let again = f.release("same-bytes");
    assert_eq!(again.cid, same.cid);
    f.state.lock().unwrap().descended = false;
    let before = landing_state(&f);

    let forward = f
        .store
        .land_expected(
            &same.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::Forward,
            Some(&same.cid),
        )
        .unwrap_err();
    assert_eq!(forward.kind, "non-descendant");
    assert_eq!(landing_state(&f), before);

    let landed = f
        .store
        .land_expected(
            &same.cid,
            &f.commit(),
            f.tmp.path(),
            rebase("dev was rewritten"),
            Some(&same.cid),
        )
        .unwrap();
    assert_eq!(landed.ring, "lineage-rebased");
    assert_eq!(
        landed.extra["rebasedFrom"],
        json!({"cid":same.cid,"commit":old_commit})
    );
    let current: Value = read_json(&f.store.root.join("current.json")).unwrap();
    assert_eq!(current["commit"], f.commit());
    assert_eq!(current["cid"], same.cid);
}

#[test]
fn lineage_rebase_refuses_identical_bytes_on_a_descendant_or_unchanged_commit() {
    let f = Fixture::new("epr");
    let same = f.release("same-bytes");
    f.land(&same).unwrap();
    let before = landing_state(&f);
    assert_eq!(
        f.store
            .land_expected(
                &same.cid,
                &f.commit(),
                f.tmp.path(),
                rebase("nothing moved"),
                Some(&same.cid)
            )
            .unwrap_err()
            .kind,
        "rebase-not-needed"
    );
    assert_eq!(landing_state(&f), before);
    f.state.lock().unwrap().head = "b".repeat(40);
    f.release("same-bytes");
    f.state.lock().unwrap().descended = true;
    let before = landing_state(&f);
    assert_eq!(
        f.store
            .land_expected(
                &same.cid,
                &f.commit(),
                f.tmp.path(),
                rebase("a descendant"),
                Some(&same.cid)
            )
            .unwrap_err()
            .kind,
        "rebase-not-needed"
    );
    assert_eq!(landing_state(&f), before);
}

#[test]
fn re_ingest_keeps_a_lineage_rebased_ring_and_its_fields() {
    let f = Fixture::new("epr");
    let old = f.release("old-lineage");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let rebased = f.release("rebased-lineage");
    f.state.lock().unwrap().descended = false;
    f.store
        .land_expected(
            &rebased.cid,
            &f.commit(),
            f.tmp.path(),
            rebase("dev was rewritten"),
            Some(&old.cid),
        )
        .unwrap();
    f.release("rebased-lineage");
    let reloaded = f.store.record(&rebased.cid).unwrap();
    assert_eq!(reloaded.ring, "lineage-rebased");
    assert!(reloaded.extra.contains_key("rebasedFrom"));
    assert_eq!(reloaded.extra["rebaseReason"], "dev was rewritten");
}

#[test]
fn lineage_rebase_keeps_unpublished_and_unhealthy_refusals_with_head_unchanged() {
    let f = Fixture::new("epr");
    let old = f.release("old-lineage");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = f.release("candidate");
    {
        let mut state = f.state.lock().unwrap();
        state.descended = false;
        state.published = false;
    }
    let before = landing_state(&f);
    let unpublished = f
        .store
        .land_expected(
            &candidate.cid,
            &f.commit(),
            f.tmp.path(),
            rebase("dev was rewritten"),
            Some(&old.cid),
        )
        .unwrap_err();
    assert_eq!(unpublished.kind, "unpublished", "{unpublished:?}");
    assert_eq!(landing_state(&f), before);
    {
        let mut state = f.state.lock().unwrap();
        state.published = true;
        state.health_fail = true;
    }
    let unhealthy = f
        .store
        .land_expected(
            &candidate.cid,
            &f.commit(),
            f.tmp.path(),
            rebase("dev was rewritten"),
            Some(&old.cid),
        )
        .unwrap_err();
    assert_eq!(unhealthy.kind, "health-flow-failed", "{unhealthy:?}");
    assert_eq!(landing_state(&f), before);
}

#[test]
fn a_forward_re_land_of_a_rebased_release_records_an_ordinary_landing() {
    let f = Fixture::new("epr");
    let old = f.release("old-lineage");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let rebased = f.release("rebased-lineage");
    f.state.lock().unwrap().descended = false;
    f.store
        .land_expected(
            &rebased.cid,
            &f.commit(),
            f.tmp.path(),
            rebase("dev was rewritten"),
            Some(&old.cid),
        )
        .unwrap();
    f.state.lock().unwrap().head = "c".repeat(40);
    f.release("rebased-lineage");
    f.state.lock().unwrap().descended = true;
    let again = f
        .store
        .land_expected(
            &rebased.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::Forward,
            Some(&rebased.cid),
        )
        .unwrap();
    assert_eq!(again.ring, "landed");
    assert!(!again.extra.contains_key("rebasedFrom"));
    assert!(!again.extra.contains_key("rebaseReason"));
    let current: Value = read_json(&f.store.root.join("current.json")).unwrap();
    assert_eq!(current["commit"], f.commit());
}

#[test]
fn lineage_rebase_requires_an_existing_explicit_matching_prior() {
    let f = Fixture::new("epr");
    let current = f.release("current-lineage");
    f.land(&current).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = f.release("candidate-lineage");
    let wrong = f.release("wrong-prior");
    f.state.lock().unwrap().descended = false;
    let transition = || Transition::RebaseLineage {
        reason: "the published branch was rebased".into(),
    };
    let before = landing_state(&f);

    assert_eq!(
        f.store
            .land(&candidate.cid, &f.commit(), f.tmp.path(), transition())
            .unwrap_err()
            .kind,
        "rebase-needs-expect"
    );
    assert_eq!(
        f.store
            .land_expected(
                &candidate.cid,
                &f.commit(),
                f.tmp.path(),
                transition(),
                None,
            )
            .unwrap_err()
            .kind,
        "rebase-needs-expect"
    );
    assert_eq!(
        f.store
            .land_expected(
                &candidate.cid,
                &f.commit(),
                f.tmp.path(),
                transition(),
                Some(&wrong.cid),
            )
            .unwrap_err()
            .kind,
        "current-moved"
    );
    assert_eq!(landing_state(&f), before);

    let empty = Fixture::new("epr");
    let candidate = empty.release("candidate-without-current");
    assert_eq!(
        empty
            .store
            .land_expected(
                &candidate.cid,
                &empty.commit(),
                empty.tmp.path(),
                transition(),
                Some(&candidate.cid),
            )
            .unwrap_err()
            .kind,
        "rebase-needs-expect"
    );
}

#[test]
fn lineage_rebase_refuses_an_empty_reason() {
    let f = Fixture::new("epr");
    let current = f.release("current-lineage");
    f.land(&current).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = f.release("candidate-lineage");
    f.state.lock().unwrap().descended = false;
    let before = landing_state(&f);

    let error = f
        .store
        .land_expected(
            &candidate.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::RebaseLineage {
                reason: "  ".into(),
            },
            Some(&current.cid),
        )
        .unwrap_err();

    assert_eq!(error.kind, "rebase-needs-reason");
    assert_eq!(landing_state(&f), before);
}

#[test]
fn lineage_rebase_refuses_when_current_moves_during_health() {
    let f = Fixture::new("epr");
    let current = f.release("current-lineage");
    f.land(&current).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = f.release("candidate-lineage");
    let moved = f.release("concurrent-lineage");
    {
        let mut state = f.state.lock().unwrap();
        state.descended = false;
        state.health_move = Some(moved.cid.clone());
    }

    let error = f
        .store
        .land_expected(
            &candidate.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::RebaseLineage {
                reason: "the published branch was rebased".into(),
            },
            Some(&current.cid),
        )
        .unwrap_err();

    assert_eq!(error.kind, "current-moved");
    assert_eq!(f.store.head("current"), Some(moved.cid));
}

#[test]
fn lineage_rebase_keeps_dirty_unverified_and_commit_mismatch_refusals() {
    let transition = || Transition::RebaseLineage {
        reason: "the published branch was rebased".into(),
    };

    let dirty = Fixture::new("epr");
    let dirty_current = dirty.release("dirty-current");
    dirty.land(&dirty_current).unwrap();
    dirty.state.lock().unwrap().head = "b".repeat(40);
    let mut dirty_candidate = dirty.release("dirty-candidate");
    dirty_candidate.sources[0].tree_clean = false;
    dirty.store.save(&dirty_candidate).unwrap();
    assert_eq!(
        dirty
            .store
            .land_expected(
                &dirty_candidate.cid,
                &dirty.commit(),
                dirty.tmp.path(),
                transition(),
                Some(&dirty_current.cid),
            )
            .unwrap_err()
            .kind,
        "dirty-build"
    );

    let unverified = Fixture::new("epr");
    let unverified_current = unverified.release("unverified-current");
    unverified.land(&unverified_current).unwrap();
    unverified.state.lock().unwrap().head = "b".repeat(40);
    let unverified_candidate = unverified.release("unverified-candidate");
    atomic_bytes(
        &unverified
            .store
            .root
            .join(&unverified_candidate.cid)
            .join("epr"),
        b"tampered",
        0o555,
    )
    .unwrap();
    assert_eq!(
        unverified
            .store
            .land_expected(
                &unverified_candidate.cid,
                &unverified.commit(),
                unverified.tmp.path(),
                transition(),
                Some(&unverified_current.cid),
            )
            .unwrap_err()
            .kind,
        "candidate-absent"
    );

    let mismatch = Fixture::new("epr");
    let mismatch_current = mismatch.release("mismatch-current");
    mismatch.land(&mismatch_current).unwrap();
    mismatch.state.lock().unwrap().head = "b".repeat(40);
    let mismatch_candidate = mismatch.release("mismatch-candidate");
    assert_eq!(
        mismatch
            .store
            .land_expected(
                &mismatch_candidate.cid,
                &"c".repeat(40),
                mismatch.tmp.path(),
                transition(),
                Some(&mismatch_current.cid),
            )
            .unwrap_err()
            .kind,
        "commit-mismatch"
    );
}
#[test]
fn land_refuses_current_moved_naming_both() {
    let f = Fixture::new("epr");
    let current = f.release("current");
    let expected = f.release("expected");
    let candidate = f.release("candidate");
    f.land(&current).unwrap();
    f.state.lock().unwrap().descended = false;

    let error = f
        .land_expected(&candidate, Some(&expected.cid))
        .unwrap_err();

    assert_eq!(error.kind, "current-moved");
    assert!(error.detail.contains(&expected.cid), "{}", error.detail);
    assert!(error.detail.contains(&current.cid), "{}", error.detail);
    assert_eq!(f.store.head("current"), Some(current.cid));
}
#[test]
fn expect_none_refuses_when_current_exists() {
    let f = Fixture::new("epr");
    let current = f.release("current");
    let candidate = f.release("candidate");
    f.land(&current).unwrap();
    f.state.lock().unwrap().calls.clear();

    let error = f.land_expected(&candidate, None).unwrap_err();

    assert_eq!(error.kind, "current-moved");
    assert!(error.detail.contains("expected none"), "{}", error.detail);
    assert!(error.detail.contains(&current.cid), "{}", error.detail);
    assert!(!f
        .state
        .lock()
        .unwrap()
        .calls
        .iter()
        .any(|call| call.args.iter().any(|arg| arg == "--check")));
}
#[test]
fn failing_check_leaves_current_byte_identical() {
    let f = Fixture::new("epr");
    let current = f.release("current");
    let candidate = f.release("candidate");
    f.land(&current).unwrap();
    let before = fs::read(f.store.root.join("current.json")).unwrap();
    f.state.lock().unwrap().peer_check_fail = true;

    let error = f.land_expected(&candidate, Some(&current.cid)).unwrap_err();

    assert_eq!(error.kind, "health-peer-check-failed");
    assert_eq!(fs::read(f.store.root.join("current.json")).unwrap(), before);
    let record = f.store.record(&candidate.cid).unwrap();
    assert!(record.extra["refusals"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["kind"] == "health-peer-check-failed"));
}
#[test]
fn unsupported_check_lands_with_note() {
    let f = Fixture::new("epr");
    let candidate = f.release("pre-s1");
    f.state.lock().unwrap().peer_check_unsupported = true;

    f.land_expected(&candidate, None).unwrap();

    assert_eq!(f.store.head("current"), Some(candidate.cid.clone()));
    let record = f.store.record(&candidate.cid).unwrap();
    assert!(record.extra["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["kind"] == "peer-check-unsupported"));
}
#[test]
fn a_not_a_device_check_still_lands() {
    let f = Fixture::new("epr");
    let candidate = f.release("non-device");
    f.state.lock().unwrap().peer_check_not_device = true;

    f.land_expected(&candidate, None).unwrap();

    assert_eq!(f.store.head("current"), Some(candidate.cid.clone()));
    let record = f.store.record(&candidate.cid).unwrap();
    assert!(record.extra["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["kind"] == "peer-check-not-a-device"));
}
/// A device that supervises `peer serve` refuses a candidate whose check proves nothing, and
/// keeps its committed head byte-identical.
fn refused_while_peer_serving_is_required(prepare: impl Fn(&mut State), kind: &str) {
    let mut f = Fixture::new("epr");
    f.store = f.store.clone().with_peer_serving(PeerServing::Required);
    let current = f.release("current");
    let candidate = f.release("candidate");
    f.land(&current).unwrap();
    let before = fs::read(f.store.root.join("current.json")).unwrap();
    prepare(&mut f.state.lock().unwrap());

    let error = f.land_expected(&candidate, Some(&current.cid)).unwrap_err();

    assert_eq!(error.kind, kind);
    assert!(
        error.detail.contains("supervised `epr peer serve`"),
        "{}",
        error.detail
    );
    assert!(error.detail.contains("--stop"), "{}", error.detail);
    assert_eq!(f.store.head("current"), Some(current.cid.clone()));
    assert_eq!(fs::read(f.store.root.join("current.json")).unwrap(), before);
    let record = f.store.record(&candidate.cid).unwrap();
    assert!(record.extra["refusals"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["kind"] == kind));
}
#[test]
fn unsupported_check_refuses_while_a_peer_process_is_declared() {
    refused_while_peer_serving_is_required(
        |state| state.peer_check_unsupported = true,
        "peer-check-unsupported",
    );
}
#[test]
fn not_a_device_check_refuses_while_a_peer_process_is_declared() {
    refused_while_peer_serving_is_required(
        |state| state.peer_check_not_device = true,
        "peer-check-not-a-device",
    );
}
#[test]
fn a_revert_lands_with_a_note_while_a_forward_refuses_under_a_declared_peer() {
    let mut f = Fixture::new("epr");
    f.store = f.store.clone().with_peer_serving(PeerServing::Required);
    let good = f.release("pre-check-good");
    let bad = f.release("bad-current");
    let forward = f.release("forward-candidate");
    f.land(&good).unwrap();
    f.land(&bad).unwrap();
    for kind in ["peer-check-unsupported", "peer-check-not-a-device"] {
        {
            let mut state = f.state.lock().unwrap();
            state.peer_check_unsupported = kind == "peer-check-unsupported";
            state.peer_check_not_device = kind == "peer-check-not-a-device";
        }

        let error = f.land_expected(&forward, Some(&bad.cid)).unwrap_err();
        assert_eq!(error.kind, kind);
        assert_eq!(f.store.head("current"), Some(bad.cid.clone()));

        let landed = f
            .store
            .land_expected(
                &good.cid,
                &f.commit(),
                f.tmp.path(),
                Transition::Revert,
                Some(&bad.cid),
            )
            .unwrap();
        assert_eq!(landed.ring, "reverted");
        assert_eq!(f.store.head("current"), Some(good.cid.clone()));
        let record = f.store.record(&good.cid).unwrap();
        assert!(record.extra["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["kind"] == kind
                && row["detail"]
                    .as_str()
                    .is_some_and(|d| d.contains("supervised `epr peer serve` is declared"))));
        // Put the bad release back as current for the next kind.
        {
            let mut state = f.state.lock().unwrap();
            state.peer_check_unsupported = false;
            state.peer_check_not_device = false;
        }
        f.land_expected(&bad, Some(&good.cid)).unwrap();
    }
}
#[test]
fn a_passing_check_lands_while_a_peer_process_is_declared() {
    let mut f = Fixture::new("epr");
    f.store = f.store.clone().with_peer_serving(PeerServing::Required);
    let candidate = f.release("serving");

    f.land_expected(&candidate, None).unwrap();

    assert_eq!(f.store.head("current"), Some(candidate.cid.clone()));
}
#[test]
fn revert_to_pre_s1_release_lands() {
    let f = Fixture::new("epr");
    let old = f.release("pre-s1");
    let newer = f.release("newer");
    f.land(&old).unwrap();
    f.land(&newer).unwrap();
    {
        let mut state = f.state.lock().unwrap();
        state.peer_check_unsupported = true;
        state.calls.clear();
    }

    let landed = f
        .store
        .land_expected(
            &old.cid,
            &f.commit(),
            f.tmp.path(),
            Transition::Revert,
            Some(&newer.cid),
        )
        .unwrap();

    assert_eq!(landed.ring, "reverted");
    assert!(!landed.extra.contains_key("rebasedFrom"));
    assert!(!landed.extra.contains_key("rebaseReason"));
    assert_eq!(f.store.head("current"), Some(old.cid.clone()));
    assert!(f.state.lock().unwrap().calls.iter().any(|call| {
        call.program.contains(&old.cid)
            && call
                .args
                .starts_with(&["peer".into(), "serve".into(), "--check".into()])
    }));
    let record = f.store.record(&old.cid).unwrap();
    assert!(record.extra["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["kind"] == "peer-check-unsupported"));
}
#[test]
fn bootstrap_keeps_one_expected_prior_across_cached_candidates() {
    let f = Fixture::new("epr");
    let current = f.release("damaged-current");
    let candidate_a = f.release("candidate-a");
    let candidate_b = f.release("candidate-b");
    let moved = f.release("concurrent-move");
    f.head(&current);
    atomic_bytes(
        &f.store.root.join(&current.cid).join("epr"),
        b"damaged",
        0o755,
    )
    .unwrap();
    let failed = [&candidate_a, &candidate_b, &moved]
        .into_iter()
        .min_by(|left, right| left.cid.cmp(&right.cid))
        .unwrap();
    {
        let mut state = f.state.lock().unwrap();
        state.health_bad = Some(failed.cid.clone());
        state.health_move = Some(moved.cid.clone());
    }

    let error = f.store.bootstrap(f.tmp.path(), None).unwrap_err();

    assert_eq!(error.kind, "current-moved");
    assert!(error.detail.contains(&current.cid), "{}", error.detail);
    assert!(error.detail.contains(&moved.cid), "{}", error.detail);
    assert_eq!(f.store.head("current"), Some(moved.cid.clone()));
    let failed = f.store.record(&failed.cid).unwrap();
    assert!(failed.extra["refusals"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["kind"] == "health-flow-failed"));
}
#[test]
fn test_reingest_preserves_primary_provenance_and_appends_sources() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    f.land(&a).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let b = f.release("a");
    assert_eq!(b.cid, a.cid);
    assert_eq!(b.provenance.source_commit, a.provenance.source_commit);
    assert_eq!(b.sources.len(), 2);
    f.land(&b).unwrap();
}
#[test]
fn reingesting_an_existing_release_keeps_its_first_ingested_at() {
    let f = Fixture::new("epr");
    let first = f.release("same-release");
    let mut stored = f.store.record(&first.cid).unwrap();
    stored.provenance.ingested_at = "2026-11-25T18:44:00Z".into();
    f.store.save(&stored).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);

    let reingested = f.release("same-release");

    assert_eq!(reingested.cid, first.cid);
    assert_eq!(reingested.provenance.ingested_at, "2026-11-25T18:44:00Z");
    assert!(reingested.sources.iter().any(|source| {
        source.source_commit == "b".repeat(40)
            && source.ingested_at != reingested.provenance.ingested_at
    }));
    assert_eq!(
        reingested.last_ingested_at(),
        reingested
            .sources
            .iter()
            .map(|source| source.ingested_at.as_str())
            .max()
            .unwrap()
    );
}

#[test]
fn saved_release_does_not_store_derived_or_legacy_last_ingested_at() {
    let mut f = Fixture::new("epr");
    f.store = f.store.clone().with_now("2026-11-26T08:00:00Z");
    let mut release = f.release("derived-recency");
    release
        .extra
        .insert("lastIngestedAt".into(), json!("2099-01-01T00:00:00Z"));
    f.store.save(&release).unwrap();

    let record: Value =
        files::read_json(&f.store.root.join(&release.cid).join("record.json")).unwrap();
    assert_eq!(record["ingestedAt"], json!("2026-11-26T08:00:00Z"));
    assert!(record.get("lastIngestedAt").is_none());
}

#[test]
fn shared_release_recency_fixtures_match_expected_times_and_cid_tie_order() {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ExpectedCase {
        name: String,
        last_ingested_at: String,
    }
    #[derive(serde::Deserialize)]
    struct Expected {
        cases: Vec<ExpectedCase>,
        order: Vec<String>,
    }

    let fixture_path = ["tests", "fixtures", "release-recency"].join(std::path::MAIN_SEPARATOR_STR);
    // gate-reads(eprfs): elohim/eprfs/device-runtime/tests/fixtures/release-recency
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture_path);
    let expected: Expected = files::read_json(&root.join("expected.json")).unwrap();
    let f = Fixture::new("epr");
    let mut names_by_cid = BTreeMap::new();
    for case in expected.cases {
        let source = root.join(&case.name).join("record.json");
        let record: Release = files::read_json(&source)
            .unwrap_or_else(|| panic!("missing recency fixture {}", case.name));
        assert_eq!(
            record.last_ingested_at(),
            case.last_ingested_at,
            "{}",
            case.name
        );
        let artifact = f.store.root.join(&record.cid);
        fs::create_dir_all(&artifact).unwrap();
        fs::copy(source, artifact.join("record.json")).unwrap();
        names_by_cid.insert(record.cid, case.name);
    }

    assert_eq!(
        f.store
            .records()
            .into_iter()
            .map(|record| names_by_cid.remove(&record.cid).unwrap())
            .collect::<Vec<_>>(),
        expected.order
    );
}

#[test]
fn declared_selection_prefers_identical_bytes_reingested_after_a_newer_build() {
    use ark_core::declaration::{Follow, FollowMode};

    let mut f = Fixture::new("epr");
    let reingested = f.release("reingested-candidate");
    let newer_build = f.release("different-newer-candidate");
    age(&f, &reingested, "2026-01-01T00:00:00Z");
    age(&f, &newer_build, "2026-11-25T00:00:00Z");
    f.store = f.store.clone().with_now("2026-11-26T00:00:00Z");

    let refreshed = f.release("reingested-candidate");
    let result = f
        .store
        .follow_declared(
            f.tmp.path(),
            None,
            &Follow {
                channel: "bin:epr".into(),
                mode: FollowMode::Observe,
                pin: None,
            },
        )
        .unwrap();

    assert_eq!(refreshed.cid, reingested.cid);
    assert_eq!(result["observed"], reingested.cid);
}
#[test]
fn test_retried_ingest_and_refusal_refresh_their_rows_instead_of_growing() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    for _ in 0..3 {
        assert_eq!(f.release("a").cid, a.cid);
    }
    let unpublished = Refusal::new(
        "unpublished",
        "commit is not contained in any published reference",
    );
    for _ in 0..3 {
        f.store.record_refusal(&a.cid, &unpublished);
    }
    f.store.record_refusal(
        &a.cid,
        &Refusal::new("dirty-build", "ingested from a dirty tree"),
    );
    let record = f.store.record(&a.cid).unwrap();
    assert_eq!(record.sources.len(), 1, "{:?}", record.sources);
    let kinds: Vec<_> = record.extra["refusals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["kind"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(kinds, ["unpublished", "dirty-build"]);
}
#[test]
fn test_land_ancestry_uses_current_json_not_mutable_ingest_provenance() {
    let f = Fixture::new("epr");
    let mut a = f.release("a");
    f.land(&a).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let b = f.release("b");
    a.provenance.source_commit = f.commit();
    f.store.save(&a).unwrap();
    f.state.lock().unwrap().descended = false;
    assert_eq!(f.land(&b).unwrap_err().kind, "non-descendant");
    let s = f.state.lock().unwrap();
    assert!(s
        .calls
        .iter()
        .any(|c| c.args.contains(&"merge-base".into()) && c.args.contains(&"a".repeat(40))));
}
#[test]
fn test_health_runs_outside_lock_and_checkout_is_revalidated_afterward() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.state.lock().unwrap().health_dirty = true;
    assert_eq!(f.land(&r).unwrap_err().kind, "checkout-dirty");
    assert!(f.store.head("current").is_none());
}
#[test]
fn test_land_refuses_when_current_moves_during_health() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    let b = f.release("b");
    let c = f.release("c");
    f.land(&a).unwrap();
    f.state.lock().unwrap().health_move = Some(c.cid.clone());
    assert_eq!(f.land(&b).unwrap_err().kind, "current-moved");
    assert_eq!(f.store.head("current"), Some(c.cid));
}
#[test]
fn test_land_refuses_failed_health_without_moving_current() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    f.land(&a).unwrap();
    let b = f.release("b");
    f.state.lock().unwrap().health_fail = true;
    assert_eq!(f.land(&b).unwrap_err().kind, "health-flow-failed");
    assert_eq!(f.store.head("current"), Some(a.cid));
}
#[test]
fn test_land_checks_record_head_and_checkout_cleanliness() {
    let f = Fixture::new("epr");
    let mut r = f.release("a");
    r.sources[0].tree_clean = false;
    f.store.save(&r).unwrap();
    assert_eq!(f.land(&r).unwrap_err().kind, "dirty-build");
    r.sources[0].tree_clean = true;
    f.store.save(&r).unwrap();
    assert_eq!(
        f.store
            .land(&r.cid, "missing", f.tmp.path(), Transition::Forward)
            .unwrap_err()
            .kind,
        "commit-mismatch"
    );
    f.state.lock().unwrap().head = "b".repeat(40);
    assert_eq!(
        f.store
            .land(
                &r.cid,
                &r.provenance.source_commit,
                f.tmp.path(),
                Transition::Forward,
            )
            .unwrap_err()
            .kind,
        "head-mismatch"
    );
    f.state.lock().unwrap().head = r.provenance.source_commit.clone();
    f.state.lock().unwrap().dirty = true;
    assert_eq!(f.land(&r).unwrap_err().kind, "checkout-dirty");
}
#[test]
fn test_land_requires_descent_unless_revert() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    f.land(&a).unwrap();
    let b = f.release("b");
    f.state.lock().unwrap().descended = false;
    assert_eq!(f.land(&b).unwrap_err().kind, "non-descendant");
    assert_eq!(
        f.store
            .land(&b.cid, &f.commit(), f.tmp.path(), Transition::Revert)
            .unwrap()
            .ring,
        "reverted"
    );
    assert_eq!(f.store.head("previous"), Some(a.cid));
}
#[test]
fn test_gc_holds_lock_and_keeps_heads_live_pins_and_grace() {
    let f = Fixture::new("epr");
    let rows: Vec<_> = [
        "current",
        "previous",
        "live",
        "ownerless",
        "recent",
        "garbage",
    ]
    .into_iter()
    .map(|s| f.release(s))
    .collect();
    for r in &rows {
        age(&f, r, "2026-01-01T00:00:00Z");
    }
    f.head(&rows[0]);
    atomic_link(&f.store.root.join("previous"), Path::new(&rows[1].cid)).unwrap();
    atomic_json(
        &f.store.root.join("current.json"),
        &json!({"cid":rows[0].cid,"commit":f.commit(),"previous":rows[1].cid}),
    )
    .unwrap();
    proc_entry(&f.path("proc"), 200, 1, "codex", 20);
    for (key, r, pid, start) in [
        ("live", &rows[2], Some(200), Some("20")),
        ("ownerless", &rows[3], None, None),
        ("dead", &rows[5], Some(200), Some("10")),
    ] {
        atomic_json(
            &f.store.root.join("sessions").join(key),
            &Pin {
                running_cid: None,
                source: None,
                cid: r.cid.clone(),
                session: key.into(),
                pinned_at: "2026-10-23T00:00:00Z".into(),
                owner_pid: pid,
                owner_start_time: start.map(str::to_owned),
                provisional: false,
            },
        )
        .unwrap();
    }
    age(&f, &rows[4], "2026-10-23T00:00:00Z");
    let result = f
        .store
        .gc(&f.path("proc"), parse_time("2026-10-24T00:00:00Z"))
        .unwrap();
    assert_eq!(result["kept"].as_array().unwrap().len(), 5);
    assert_eq!(result["removed"], json!([rows[5].cid]));
    assert_eq!(result["removedSessions"], json!(["dead"]));
}
#[test]
fn test_gc_keeps_an_old_artifact_used_within_fourteen_days() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    age(&f, &r, "2026-01-01T00:00:00Z");
    f.store.touch_used(&r.cid).unwrap();
    let at = parse_time("2026-10-24T00:00:00Z").unwrap();
    fs::File::open(f.store.root.join(&r.cid).join(".used"))
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(at - 13 * 86400))
        .unwrap();
    assert_eq!(
        f.store.gc(&f.path("proc"), Some(at)).unwrap()["removed"],
        json!([])
    );
}

#[test]
fn gc_keeps_a_release_whose_identical_bytes_were_just_reingested() {
    let mut f = Fixture::new("epr");
    let release = f.release("reingested-before-gc");
    age(&f, &release, "2026-01-01T00:00:00Z");
    f.store = f.store.clone().with_now("2026-11-26T00:00:00Z");

    let refreshed = f.release("reingested-before-gc");
    let result = f.store.gc(&f.path("proc"), None).unwrap();

    assert_eq!(refreshed.cid, release.cid);
    assert_eq!(result["removed"], json!([]));
    assert!(result["kept"]
        .as_array()
        .unwrap()
        .contains(&json!(release.cid)));
}
#[test]
fn test_exec_pin_lock_timeout_falls_back_to_current_with_one_warning() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    let _lock = Lock::acquire(&f.store.root, Duration::ZERO).unwrap();
    let result = f
        .store
        .resolve(None, Some(&identity("waiting")), &|_| None, true)
        .unwrap();
    assert_eq!(result.source, "current-lock-timeout");
    assert_eq!(result.cid, Some(r.cid));
    assert!(!f.store.root.join("sessions/waiting").exists());
}
#[test]
fn test_other_lock_waits_refuse_with_a_clear_bound() {
    let t = tempfile::tempdir().unwrap();
    let _lock = Lock::acquire(t.path(), Duration::ZERO).unwrap();
    let Err(e) = Lock::acquire(t.path(), Duration::from_millis(10)) else {
        panic!("lock must refuse")
    };
    assert_eq!(e.kind, "lock-timeout");
    assert!(e.detail.contains("0.01s"));
}
#[test]
fn test_bootstrap_environment_uses_gate_toolchain_and_resource_caps() {
    let f = Fixture::new("epr");
    atomic_json(&f.path("genesis/agentic/pool-policy.json"),&json!({"cargo_env_overrides":{"*":{"RUSTUP_TOOLCHAIN":"1.96.1"},"eprfs":{"CARGO_BUILD_JOBS":"1","RUST_TEST_THREADS":"1"}}})).unwrap();
    let e = f.store.build_environment(f.tmp.path(), &f.path("target"));
    assert_eq!(e["RUSTUP_TOOLCHAIN"].as_deref(), Some("1.96.1"));
    assert_eq!(e["CARGO_BUILD_JOBS"].as_deref(), Some("1"));
    assert_eq!(e["RUSTFLAGS"].as_deref(), Some(""));
}
#[test]
fn epr_builds_its_c_at_the_declared_target_as_the_gate_does() {
    let policy = |workspaces: Value| {
        json!({"declared_targets": {
            "_comment": "fixture",
            "x86_64-unknown-linux-gnu": {
                "isa": "x86-64",
                "cflags": "-march=x86-64",
                "env": {"CC_ENABLE_DEBUG_OUTPUT": "1"},
                "workspaces": workspaces
            }
        }})
    };
    let build_env = |tool: &str, policy: &Value| {
        let f = Fixture::new(tool);
        atomic_json(&f.path("genesis/agentic/pool-policy.json"), policy).unwrap();
        f.store
            .build_environment(f.tmp.path(), &f.path("target"))
            .into_iter()
            .filter_map(|(name, value)| Some((name, value?)))
            .filter(|(name, _)| !matches!(name.as_str(), "RUSTFLAGS" | "CARGO_TARGET_DIR"))
            .collect::<BTreeMap<String, String>>()
    };
    let listed = policy(json!(["elohim/eprfs", "elohim"]));
    let declared: BTreeMap<String, String> = [
        ("CC_ENABLE_DEBUG_OUTPUT", "1"),
        ("CFLAGS_x86_64_unknown_linux_gnu", "-march=x86-64"),
        ("CXXFLAGS_x86_64_unknown_linux_gnu", "-march=x86-64"),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect();
    assert_eq!(build_env("epr", &listed), declared);
    // Another tool, a workspace the record does not list, and no record: as before.
    assert!(build_env("brit", &listed).is_empty());
    assert!(build_env("epr", &policy(json!(["elohim"]))).is_empty());
    assert!(build_env("epr", &json!({})).is_empty());
}
#[test]
fn the_declared_c_target_is_looked_up_for_the_host_of_the_builds_own_toolchain() {
    let f = Fixture::new("epr");
    atomic_json(
        &f.path("genesis/agentic/pool-policy.json"),
        &json!({
            "cargo_env_overrides": {"*": {"RUSTUP_TOOLCHAIN": "1.100.0"}},
            "declared_targets": {"x86_64-unknown-linux-gnu": {
                "cflags": "-march=x86-64",
                "workspaces": ["elohim/eprfs"]
            }}
        }),
    )
    .unwrap();
    let env = f.store.build_environment(f.tmp.path(), &f.path("target"));
    assert_eq!(
        env["CFLAGS_x86_64_unknown_linux_gnu"].as_deref(),
        Some("-march=x86-64")
    );
    let state = f.state.lock().unwrap();
    let probe = state.calls.iter().find(|c| c.program == "rustc").unwrap();
    // rustup picks a toolchain by this variable, then by the directory it runs in.
    assert_eq!(probe.env["RUSTUP_TOOLCHAIN"].as_deref(), Some("1.100.0"));
    assert_eq!(probe.cwd, Some(f.path("elohim/eprfs")));
}
#[test]
fn test_headless_bootstrap_resumes_an_existing_candidate() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    assert_eq!(f.store.bootstrap(f.tmp.path(), None).unwrap().cid, r.cid);
    assert_eq!(f.store.head("current"), Some(r.cid));
    assert!(!f
        .state
        .lock()
        .unwrap()
        .calls
        .iter()
        .any(|c| c.program == "cargo" && c.args[0] == "build"));
}
#[test]
fn test_guard_installs_only_after_a_verified_head_into_persistent_device_bin() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    assert_eq!(f.install().unwrap_err().kind, "unverified-current");
    assert!(!f.path("cargo-bin/epr").exists());
    f.head(&r);
    let result = f.install().unwrap();
    assert_eq!(result["head"], r.cid);
    assert_eq!(
        f.path("cargo-bin/epr").canonicalize().unwrap(),
        f.path("bin/bin-launch")
    );
}
#[test]
fn test_guard_uses_the_shared_bin_store_override() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    f.install().unwrap();
    let s = f.state.lock().unwrap();
    let check = s
        .calls
        .iter()
        .find(|c| c.program.contains("cargo-bin"))
        .unwrap();
    assert_eq!(check.env["EPR_STORE"].as_deref(), f.store.root.to_str());
}
#[test]
fn test_guard_registry_initialization_failure_is_fail_open() {
    let t = tempfile::tempdir().unwrap();
    atomic_bytes(&t.path().join("registry"), b"invalid", 0o600).unwrap();
    assert_eq!(
        Registry::load(&t.path().join("registry")).unwrap_err().kind,
        "registry-invalid"
    );
    assert_eq!(children(t.path()).len(), 1);
}
#[test]
fn test_guard_expands_relative_install_paths_to_absolute() {
    let p = absolute(Path::new("relative/../bin")).unwrap();
    assert!(p.is_absolute());
    assert_eq!(p, std::env::current_dir().unwrap().join("bin"));
}
#[test]
fn test_guard_restores_previous_link_when_installed_verification_fails() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    fs::create_dir_all(f.path("cargo-bin")).unwrap();
    symlink(
        "/tmp/eprfs-gate-target/debug/old-epr",
        f.path("cargo-bin/epr"),
    )
    .unwrap();
    f.state.lock().unwrap().install_fail = true;
    assert_eq!(
        f.install().unwrap_err().kind,
        "launcher-verification-failed"
    );
    assert_eq!(
        fs::read_link(f.path("cargo-bin/epr")).unwrap(),
        Path::new("/tmp/eprfs-gate-target/debug/old-epr")
    );
}
#[test]
fn test_guard_leaves_existing_path_entry_untouched_when_bootstrap_refuses() {
    let f = Fixture::new("epr");
    atomic_bytes(&f.path("cargo-bin/epr"), b"sentinel", 0o755).unwrap();
    assert!(f.install().is_err());
    assert_eq!(fs::read(f.path("cargo-bin/epr")).unwrap(), b"sentinel");
}
#[test]
fn test_cleanliness_is_judged_over_epr_sources_not_hook_ledgers() {
    let f = Fixture::new("epr");
    f.state.lock().unwrap().metadata =
        Some(json!({"packages":[{"source":null,"manifest_path":f.path("src/Cargo.toml")}]}));
    assert_eq!(f.store.source_state(f.tmp.path()).unwrap()["clean"], true);
    let s = f.state.lock().unwrap();
    let c = s
        .calls
        .iter()
        .find(|c| c.args.contains(&"status".into()))
        .unwrap();
    assert!(c.args.contains(&"src".into()));
    assert!(!c.args.contains(&".".into()));
    drop(s);
    f.state.lock().unwrap().dirty = true;
    assert_eq!(f.store.source_state(f.tmp.path()).unwrap()["clean"], false);
}
#[test]
fn test_source_paths_fall_back_to_the_whole_tree_without_a_cargo_answer() {
    let f = Fixture::new("epr");
    assert_eq!(f.store.source_paths(f.tmp.path()), ["."]);
}
#[test]
fn test_source_paths_resolve_only_the_host_platform() {
    let f = Fixture::new("epr");
    let crate_dir = f.tmp.path().join("elohim/eprfs/epr-cli");
    fs::create_dir_all(&crate_dir).unwrap();
    f.state.lock().unwrap().metadata = Some(json!({"packages":[
        {"source": null, "manifest_path": crate_dir.join("Cargo.toml").display().to_string()}
    ]}));
    assert_eq!(
        f.store.source_paths(f.tmp.path()),
        [
            "elohim/eprfs",
            "elohim/eprfs/epr-cli",
            "genesis/orchestrator/manifests/runtime/workspace-device.manifest.json"
        ]
    );
    let s = f.state.lock().unwrap();
    let metadata = s.calls.iter().rev().find(|c| c.program == "cargo").unwrap();
    let at = metadata
        .args
        .iter()
        .position(|a| a == "--filter-platform")
        .unwrap();
    assert_eq!(metadata.args[at + 1], "x86_64-unknown-linux-gnu");
}
#[test]
fn test_shadows_lists_every_epr_reached_before_the_launcher() {
    let f = Fixture::new("epr");
    atomic_bytes(&f.path("bin/bin-launch"), b"launcher", 0o755).unwrap();
    for name in ["stale", "foreign", "ours", "after"] {
        fs::create_dir_all(f.path(name)).unwrap();
    }
    symlink("/gone/epr", f.path("stale/epr")).unwrap();
    atomic_bytes(&f.path("foreign/epr"), b"foreign", 0o755).unwrap();
    symlink(f.path("bin/bin-launch"), f.path("ours/epr")).unwrap();
    atomic_bytes(&f.path("after/epr"), b"later", 0o755).unwrap();
    let path = ["stale", "foreign", "ours", "after"]
        .map(|s| f.path(s).display().to_string())
        .join(":");
    let rows = f.store.shadows(&path);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["superseded"], false);
    assert_eq!(rows[1]["superseded"], false);
}
#[test]
fn test_guard_keeps_a_hand_installed_binary_and_repoints_stale_shadows() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    atomic_bytes(&f.path("cargo-bin/epr"), b"hand-built", 0o755).unwrap();
    let cid = file_cid(&f.path("cargo-bin/epr")).unwrap();
    let result = f.install().unwrap();
    assert_eq!(
        result["adopted"]["epr"],
        f.store.root.join(&cid).join("epr").display().to_string()
    );
    let r = f.store.record(&cid).unwrap();
    assert!(!r.provenance.tree_clean);
    assert_eq!(r.provenance.gate_run.as_deref(), Some("adopted-from-path"));
}
#[test]
fn adopting_held_bytes_leaves_record_identical_and_appends_one_event() {
    let f = Fixture::new("epr");
    let held = f.release("held-adoption");
    let current = f.release("current-during-adoption");
    f.head(&current);
    let record = f.store.root.join(&held.cid).join("record.json");
    let before = fs::read(&record).unwrap();
    atomic_bytes(
        &f.path("cargo-bin/epr"),
        &fs::read(f.store.root.join(&held.cid).join("epr")).unwrap(),
        0o755,
    )
    .unwrap();

    f.install().unwrap();

    assert_eq!(fs::read(record).unwrap(), before);
    let events = adoption_events(&f, &held.cid);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["kind"], "adoption");
    assert_eq!(events[0]["path"], json!(f.path("cargo-bin/epr")));
    assert_eq!(events[0]["cid"], held.cid);
    assert_eq!(
        events[0]["session"],
        json!(crate::session::resolve().session)
    );
    assert_eq!(events[0]["tool"], "epr");
    assert!(events[0]["at"].as_str().is_some());
}
#[test]
fn adopting_the_same_held_path_and_cid_twice_appends_one_event_without_a_source() {
    let f = Fixture::new("epr");
    let held = f.release("held-twice");
    let current = f.release("current-during-repeat-adoption");
    f.head(&current);
    let artifact = f.store.root.join(&held.cid);
    let record = artifact.join("record.json");
    let before = fs::read(&record).unwrap();
    for _ in 0..2 {
        atomic_bytes(
            &f.path("cargo-bin/epr"),
            &fs::read(artifact.join("epr")).unwrap(),
            0o755,
        )
        .unwrap();
        f.install().unwrap();
    }

    assert_eq!(fs::read(record).unwrap(), before);
    assert_eq!(adoption_events(&f, &held.cid).len(), 1);
    assert!(!f
        .store
        .record(&held.cid)
        .unwrap()
        .sources
        .iter()
        .any(|source| source.gate_run.as_deref() == Some("adopted-from-path")));
}
#[test]
fn adopting_unheld_bytes_ingests_an_adopted_from_path_source() {
    let f = Fixture::new("epr");
    let current = f.release("current-before-adoption");
    f.head(&current);
    atomic_bytes(&f.path("cargo-bin/epr"), b"unheld executable", 0o755).unwrap();
    let cid = file_cid(&f.path("cargo-bin/epr")).unwrap();

    f.install().unwrap();

    let adopted = f.store.record(&cid).unwrap();
    assert_eq!(
        adopted.provenance.gate_run.as_deref(),
        Some("adopted-from-path")
    );
    assert_eq!(adopted.sources.len(), 1);
    assert_eq!(
        adopted.sources[0].gate_run.as_deref(),
        Some("adopted-from-path")
    );
    assert!(!adopted.provenance.tree_clean);
    assert!(!f.store.root.join(cid).join("adoptions.jsonl").exists());
}
#[test]
fn adopting_held_record_with_an_adopted_source_never_rewrites_it() {
    let f = Fixture::new("epr");
    let held = f.release("held-with-adopted-source");
    let current = f.release("current-with-held-adopted-source");
    f.head(&current);
    let mut record = f.store.record(&held.cid).unwrap();
    record.sources.push(Provenance {
        source_commit: "unknown".into(),
        tree_clean: false,
        gate_run: Some("adopted-from-path".into()),
        ingested_at: "2026-11-25T18:44:00Z".into(),
    });
    f.store.save(&record).unwrap();
    let record_path = f.store.root.join(&held.cid).join("record.json");
    let before = fs::read(&record_path).unwrap();
    atomic_bytes(
        &f.path("cargo-bin/epr"),
        &fs::read(f.store.root.join(&held.cid).join("epr")).unwrap(),
        0o755,
    )
    .unwrap();

    f.install().unwrap();

    assert_eq!(fs::read(record_path).unwrap(), before);
    assert_eq!(adoption_events(&f, &held.cid).len(), 1);
}
#[test]
fn install_launcher_with_held_launcher_bytes_never_rewrites_record() {
    let mut f = Fixture::new("epr");
    f.store.config.bins.push("bin-launch".into());
    let held = f.release("held-launcher");
    f.head(&held);
    let artifact = f.store.root.join(&held.cid);
    let record = artifact.join("record.json");
    let before = fs::read(&record).unwrap();
    let launcher = fs::read(artifact.join("bin-launch")).unwrap();
    atomic_bytes(&f.path("native"), &launcher, 0o755).unwrap();
    atomic_bytes(&f.path("bin/bin-launch"), &launcher, 0o755).unwrap();
    crate::manifest_store::write_registry(&f.path("bin/bin-tools.json"), &f.registry).unwrap();

    f.store
        .install_launcher(
            &f.path("native"),
            &f.path("cargo-bin"),
            &f.registry,
            f.tmp.path(),
        )
        .unwrap();

    assert_eq!(fs::read(record).unwrap(), before);
    assert!(!artifact.join("adoptions.jsonl").exists());
}

#[test]
fn repeated_arrivals_skip_plain_files_equal_to_the_current_release() {
    let f = Fixture::new("epr");
    let current = f.release("current-arrival-bytes");
    f.head(&current);
    let bytes = fs::read(f.store.root.join(&current.cid).join("epr")).unwrap();

    for _ in 0..3 {
        atomic_bytes(&f.path("cargo-bin/epr"), &bytes, 0o755).unwrap();
        let result = f.install().unwrap();
        assert!(result["adopted"].as_object().unwrap().is_empty());
    }

    assert!(!f
        .store
        .root
        .join(&current.cid)
        .join("adoptions.jsonl")
        .exists());
}

#[test]
fn adoption_log_failure_warns_and_does_not_fail_launcher_installation() {
    let f = Fixture::new("epr");
    let held = f.release("held-with-unwritable-log");
    let current = f.release("current-with-unwritable-log");
    f.head(&current);
    atomic_bytes(
        &f.path("cargo-bin/epr"),
        &fs::read(f.store.root.join(&held.cid).join("epr")).unwrap(),
        0o755,
    )
    .unwrap();
    let events = f.store.root.join(&held.cid).join("adoptions.jsonl");
    symlink("missing-adoption-target", &events).unwrap();

    let result = f.install().unwrap();

    assert_eq!(
        result["adopted"]["epr"],
        json!(f.store.root.join(&held.cid).join("epr"))
    );
    assert!(events.is_symlink());
}

#[test]
fn adoption_event_does_not_make_an_old_release_recent_for_gc() {
    let mut f = Fixture::new("epr");
    let held = f.release("old-held-adoption");
    let current = f.release("current-for-old-adoption");
    age(&f, &held, "2026-01-01T00:00:00Z");
    f.store = f.store.clone().with_now("2026-11-26T00:00:00Z");
    f.head(&current);
    atomic_bytes(
        &f.path("cargo-bin/epr"),
        &fs::read(f.store.root.join(&held.cid).join("epr")).unwrap(),
        0o755,
    )
    .unwrap();
    f.install().unwrap();
    assert_eq!(adoption_events(&f, &held.cid).len(), 1);

    let result = f.store.gc(&f.path("proc"), None).unwrap();

    assert!(result["removed"]
        .as_array()
        .unwrap()
        .contains(&json!(held.cid)));
}

#[test]
fn adopting_a_held_but_tampered_release_records_repair_without_changing_provenance() {
    let f = Fixture::new("epr");
    let held = f.release("held-before-tamper");
    let current = f.release("current-while-repairing-held");
    f.head(&current);
    let first_ingest = held.provenance.ingested_at.clone();
    let original = fs::read(f.path("held-before-tamper/epr")).unwrap();
    atomic_bytes(
        &f.store.root.join(&held.cid).join("epr"),
        b"tampered",
        0o755,
    )
    .unwrap();
    atomic_bytes(&f.path("cargo-bin/epr"), &original, 0o755).unwrap();

    f.install().unwrap();

    assert_eq!(
        fs::read(f.store.root.join(&held.cid).join("epr")).unwrap(),
        original
    );
    let repaired = f.store.record(&held.cid).unwrap();
    assert_eq!(repaired.provenance.ingested_at, first_ingest);
    assert!(!repaired
        .sources
        .iter()
        .any(|source| source.gate_run.as_deref() == Some("adopted-from-path")));
    let events = adoption_events(&f, &held.cid);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["kind"], "repair");
    assert_eq!(events[0]["path"], json!(f.path("cargo-bin/epr")));
    assert_eq!(events[0]["cid"], held.cid);
}

#[test]
fn a_second_repair_from_the_same_path_appends_a_second_repair_event() {
    let f = Fixture::new("epr");
    let held = f.release("held-before-two-repairs");
    let current = f.release("current-while-repairing-held-twice");
    f.head(&current);
    let original = fs::read(f.path("held-before-two-repairs/epr")).unwrap();
    let held_path = f.store.root.join(&held.cid).join("epr");
    let adopted_path = f.path("cargo-bin/epr");

    for tamper in [b"first tamper".as_slice(), b"second tamper".as_slice()] {
        atomic_bytes(&held_path, tamper, 0o755).unwrap();
        atomic_bytes(&adopted_path, &original, 0o755).unwrap();
        f.install().unwrap();
    }

    let events = adoption_events(&f, &held.cid);
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| event["kind"] == "repair"));
    assert!(events
        .iter()
        .all(|event| event["path"] == json!(adopted_path)));
}

#[test]
fn concurrent_adoption_waits_on_ingest_lock_before_deciding_held_provenance() {
    use std::sync::mpsc;

    let f = Fixture::new("epr");
    let source = f.path("concurrent-ingest");
    fs::create_dir_all(&source).unwrap();
    atomic_bytes(&source.join("epr"), b"concurrent release", 0o755).unwrap();
    let adopted_path = f.path("plain/epr");
    let (entered_tx, entered_rx) = mpsc::channel();
    let (continue_tx, continue_rx) = mpsc::channel();
    let (attempting_tx, attempting_rx) = mpsc::channel();
    let (acquired_tx, acquired_rx) = mpsc::channel();

    let (normal, adopted) = std::thread::scope(|scope| {
        let normal_store = f.store.clone();
        let normal_source = source.clone();
        let normal = scope.spawn(move || {
            normal_store.ingest_with_payload_formats(
                &normal_source,
                &IngestOptions {
                    source_commit: Some("a".repeat(40)),
                    tree_clean: Some(true),
                    gate_run: Some("normal-ingest".into()),
                    ..Default::default()
                },
                |_| {
                    entered_tx.send(()).unwrap();
                    continue_rx.recv().unwrap();
                    Ok(None)
                },
            )
        });
        entered_rx.recv().unwrap();
        let adoption_store = f.store.clone().with_ingest_lock_observers(
            Arc::new(move || attempting_tx.send(()).unwrap()),
            Arc::new(move || acquired_tx.send(()).unwrap()),
        );
        let adoption_source = source.clone();
        let adopted = scope.spawn(move || {
            adoption_store.ingest_adoption(
                &adoption_source,
                &IngestOptions {
                    source_commit: Some("unknown".into()),
                    tree_clean: Some(false),
                    gate_run: Some("adopted-from-path".into()),
                    ..Default::default()
                },
                &adopted_path,
            )
        });
        attempting_rx.recv().unwrap();
        assert!(
            acquired_rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "adoption must not acquire while normal ingest holds the store lock"
        );
        continue_tx.send(()).unwrap();
        acquired_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        (
            normal.join().unwrap().unwrap(),
            adopted.join().unwrap().unwrap(),
        )
    });

    assert_eq!(normal.cid, adopted.cid);
    let record = f.store.record(&normal.cid).unwrap();
    assert!(!record
        .sources
        .iter()
        .any(|source| source.gate_run.as_deref() == Some("adopted-from-path")));
    assert_eq!(adoption_events(&f, &normal.cid).len(), 1);
}

#[test]
fn test_guard_preserves_distinct_plain_alias_bytes_as_separate_candidates() {
    let f = Fixture::new("brit");
    let r = f.release("a");
    f.head(&r);
    atomic_bytes(&f.path("cargo-bin/brit"), b"plain brit", 0o755).unwrap();
    atomic_bytes(&f.path("cargo-bin/rakia"), b"plain alias", 0o755).unwrap();
    let result = f.install().unwrap();
    let a = Path::new(result["adopted"]["brit"].as_str().unwrap());
    let b = Path::new(result["adopted"]["rakia"].as_str().unwrap());
    assert_ne!(a.parent(), b.parent());
    assert_eq!(fs::read(a).unwrap(), b"plain brit");
    assert_eq!(fs::read(b).unwrap(), b"plain alias");
}
#[test]
fn test_follow_adopts_a_newer_published_dev_commit_the_checkout_holds() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    f.land(&a).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let b = f.release("b");
    assert_eq!(
        f.store.follow(f.tmp.path(), None).unwrap()["followed"],
        true
    );
    assert_eq!(f.store.head("current"), Some(b.cid));
}
#[test]
fn test_follow_leaves_the_head_for_an_unpublished_or_unchanged_checkout() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    f.land(&a).unwrap();
    assert_eq!(
        f.store.follow(f.tmp.path(), None).unwrap()["followed"],
        false
    );
    {
        let mut s = f.state.lock().unwrap();
        s.head = "b".repeat(40);
        s.published = false;
    }
    assert!(f.store.follow(f.tmp.path(), None).unwrap()["why"]
        .as_str()
        .unwrap()
        .contains("not published"));
    {
        let mut s = f.state.lock().unwrap();
        s.published = true;
        s.dirty = true;
    }
    assert!(f.store.follow(f.tmp.path(), None).unwrap()["why"]
        .as_str()
        .unwrap()
        .contains("dirty"));
    assert_eq!(f.store.head("current"), Some(a.cid));
}
#[test]
fn test_unpublished_names_each_declared_ref_where_it_stands_and_the_fetch_cure() {
    // Row 14: a stale remote-tracking ref must read as stale, naming the ref and its cure.
    let f = Fixture::new("epr");
    let refs: Vec<String> = f.registry.tool("epr").unwrap().source["publishedRef"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap().to_owned())
        .collect();
    assert!(
        !refs.is_empty(),
        "the workspace registry declares published refs"
    );
    let head = "b".repeat(40);
    {
        let mut s = f.state.lock().unwrap();
        s.head = head.clone();
        s.published = false;
    }
    let detail = f
        .store
        .unpublished(f.tmp.path(), &head)
        .expect("a commit on no published ref is unpublished");
    for reference in &refs {
        // The fake resolves every ref to its head, so each reads `<ref> at <12 hex>`.
        assert!(
            detail.contains(&format!("{reference} at {}", &head[..12])),
            "{detail}"
        );
    }
    assert!(
        detail.contains("not contained in any publishedRef"),
        "{detail}"
    );
    assert!(detail.contains("brit fetch -r origin"), "{detail}");
    let refusal = f.store.require_published(f.tmp.path(), &head).unwrap_err();
    assert_eq!(
        (refusal.kind.as_str(), refusal.detail.as_str()),
        ("unpublished", detail.as_str())
    );
    f.state.lock().unwrap().published = true;
    assert_eq!(f.store.unpublished(f.tmp.path(), &head), None);
}
#[test]
fn test_follow_does_nothing_when_epr_sources_did_not_change() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    f.land(&a).unwrap();
    {
        let mut s = f.state.lock().unwrap();
        s.head = "b".repeat(40);
        s.unchanged = true;
    }
    assert_eq!(
        f.store.follow(f.tmp.path(), None).unwrap()["why"],
        "no epr source change since the landed head"
    );
}
/// A git command for the F1 identity stories, isolated from the caller's configuration.
fn real_git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_NAMESPACE")
        .env_remove("GIT_PREFIX")
        .env_remove("GIT_CONFIG")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .env_remove("GIT_CONFIG_COUNT")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A real main worktree `<base>/<name>` with one commit, and its linked worktree
/// `<base>/<name>-r` on a branch of its own. Both canonical.
fn main_and_linked(base: &Path, name: &str) -> (PathBuf, PathBuf) {
    let main = base.join(name);
    fs::create_dir_all(&main).unwrap();
    real_git(&main, &["init", "-q", "-b", "dev"]);
    fs::write(main.join("a.txt"), "a\n").unwrap();
    real_git(&main, &["add", "."]);
    real_git(&main, &["commit", "-q", "-m", "a"]);
    let linked = base.join(format!("{name}-r"));
    real_git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            &format!("{name}-root"),
            linked.to_str().unwrap(),
        ],
    );
    (main.canonicalize().unwrap(), linked.canonicalize().unwrap())
}

/// The F1 identity questions answered by real git; every other command by the fake.
struct IdentityByGit(Arc<Fake>);
impl Runner for IdentityByGit {
    fn run(&self, c: &CommandSpec) -> Result<CommandOutput> {
        let a = &c.args;
        let identity = c.program == "git"
            && (a.iter().any(|arg| {
                arg == "--is-bare-repository"
                    || arg == "--git-common-dir"
                    || arg == "--show-toplevel"
            }) || a.starts_with(&["worktree".to_owned(), "list".to_owned()]));
        if identity {
            SystemRunner.run(c)
        } else {
            self.0.run(c)
        }
    }
}

/// F1: a carrier follows from its code root R, a real linked worktree, and asks its device
/// questions of S, its real main worktree. A stale or dirty S never stops a clean, published R
/// from landing; a dirty or unpublished R refuses whatever S holds; a head that moves during
/// S's health refuses. (`health_root_is_r_main_worktree_by_git` holds the identity itself.)
#[test]
fn follow_selects_r_checks_s() {
    let f = Fixture::new("epr");
    let (s, r) = main_and_linked(f.tmp.path(), "main");
    // The fake keeps its own root (the store and the build tree live there); R and S are real.
    let fake = Arc::new(Fake {
        root: f.tmp.path().into(),
        state: f.state.clone(),
        tool: "epr".into(),
    });
    let a = f.release("a");
    f.land(&a).unwrap();
    {
        let mut state = f.state.lock().unwrap();
        state.head = "b".repeat(40);
        // S is behind and dirty: it neither selects nor builds, so it never refuses.
        state.dirty_in = vec![s.clone()];
    }
    let b = f.release("b");
    let store = f
        .store
        .clone()
        .with_runner(Arc::new(IdentityByGit(fake)))
        .with_health_root(&r, &s)
        .unwrap();
    f.state.lock().unwrap().calls.clear();
    let value = store.follow(&r, None).unwrap();
    assert_eq!(
        value["attempt"],
        json!({"outcome": "landed", "head": b.cid}),
        "{value}"
    );
    assert_eq!(value["cid"], b.cid.as_str());
    assert_eq!(f.store.head("current"), Some(b.cid.clone()));
    {
        let state = f.state.lock().unwrap();
        let cwd = |args: &[&str]| -> Vec<PathBuf> {
            state
                .calls
                .iter()
                .filter(|c| {
                    c.args
                        .starts_with(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
                })
                .filter_map(|c| c.cwd.clone())
                .collect()
        };
        assert_eq!(cwd(&["flow", "report", "scope"]), vec![s.clone()]);
        assert_eq!(cwd(&["peer", "serve", "--check"]), vec![s.clone()]);
        let check = state
            .calls
            .iter()
            .find(|c| {
                c.args
                    .starts_with(&["peer".into(), "serve".into(), "--check".into()])
            })
            .unwrap();
        assert!(check
            .args
            .windows(2)
            .any(|w| w[0] == "--root" && Path::new(&w[1]) == s));
        let status = cwd(&["status"]);
        assert!(
            !status.is_empty() && status.iter().all(|p| *p == r),
            "{status:?}"
        );
    }
    let record: Value = files::read_json(&f.store.root.join("follow.json")).unwrap();
    assert_eq!(
        record["source"],
        r.display().to_string(),
        "follow.json names R"
    );

    // A dirty R refuses, with the attempt's own outcome, though its exit would be zero.
    {
        let mut state = f.state.lock().unwrap();
        state.head = "c".repeat(40);
        state.dirty_in = vec![r.clone()];
    }
    f.release("c");
    let value = store.follow(&r, None).unwrap();
    assert_eq!(value["followed"], false);
    assert_eq!(value["attempt"]["outcome"], "refused", "{value}");
    assert_eq!(value["attempt"]["kind"], "checkout-dirty");
    // An unpublished R refuses too.
    {
        let mut state = f.state.lock().unwrap();
        state.dirty_in.clear();
        state.published = false;
    }
    let value = store.follow(&r, None).unwrap();
    assert_eq!(value["attempt"]["kind"], "unpublished", "{value}");
    assert_eq!(f.store.head("current"), Some(b.cid.clone()));
    // The head moves while S answers health: the landing refuses and current is the mover's.
    {
        let mut state = f.state.lock().unwrap();
        state.published = true;
        state.health_move = Some(a.cid.clone());
    }
    assert_eq!(store.follow(&r, None).unwrap_err().kind, "current-moved");
    assert_eq!(f.store.head("current"), Some(a.cid.clone()));

    // An unchanged follow says why the head already is R's, and which head that is: the
    // mover landed `a` at R's HEAD.
    f.state.lock().unwrap().health_move = None;
    let value = store.follow(&r, None).unwrap();
    assert_eq!(
        value["attempt"],
        json!({"outcome": "unchanged", "kind": "head-is-checkout", "head": a.cid}),
        "{value}"
    );
}

/// F1 re-check: an unchanged answer names the head the follow compared with R, and only while
/// it holds. Another session lands B, at the same commit, after this follow read A and before it
/// answers: the answer is not `unchanged` at B but a refusal, `current-moved`, naming B.
#[test]
fn unchanged_is_bound_to_the_head_it_compared() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    f.land(&a).unwrap();
    let b = f.release("b");
    let value = f.store.follow(f.tmp.path(), None).unwrap();
    assert_eq!(
        value["attempt"],
        json!({"outcome": "unchanged", "kind": "head-is-checkout", "head": a.cid}),
        "{value}"
    );
    f.state.lock().unwrap().status_move = Some(b.cid.clone());
    let value = f.store.follow(f.tmp.path(), None).unwrap();
    assert_eq!(
        value["attempt"],
        json!({"outcome": "refused", "kind": "current-moved", "head": b.cid}),
        "{value}"
    );
    assert_eq!(value["followed"], false);
    assert!(
        value["why"]
            .as_str()
            .unwrap()
            .contains(&format!("moved from {}", a.cid)),
        "{value}"
    );
    assert_eq!(f.store.head("current"), Some(b.cid.clone()));
}

/// F1 P1-2: S is accepted as the health root only when git says it is the main worktree of a
/// non-bare repository of which R is a linked worktree. A directory named like a checkout, a
/// bare repository named `.git`, a relocated `core.worktree`, R itself, a sibling linked
/// worktree, R as the main worktree and an unrelated repository are each refused.
#[test]
fn health_root_is_r_main_worktree_by_git() {
    let f = Fixture::new("epr");
    let base = f.tmp.path().canonicalize().unwrap();
    // The real runner, as `epr bin follow` uses it.
    let store = Store::new(base.join("real-store"), "epr", &f.registry).unwrap();
    let refused = |r: &Path, s: &Path| {
        let error = store
            .clone()
            .with_health_root(r, s)
            .err()
            .unwrap_or_else(|| {
                panic!(
                    "{} accepted as the health root of {}",
                    s.display(),
                    r.display()
                )
            });
        assert_eq!(error.kind, "health-root-invalid", "{error}");
        error.detail
    };
    let (s, r) = main_and_linked(&base, "main");
    assert_eq!(
        store.clone().with_health_root(&r, &s).unwrap().health_root,
        Some(s.clone())
    );

    assert!(refused(&s, &s).contains("is the main worktree itself"));
    assert!(refused(&s, &r).contains("is not the main worktree"));
    let sibling = base.join("sibling");
    real_git(
        &s,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "sibling",
            sibling.to_str().unwrap(),
        ],
    );
    assert!(refused(&r, &sibling).contains("the main worktree of"));
    let (other, _) = main_and_linked(&base, "other");
    assert!(refused(&r, &other).contains("not one repository"));
    let plain = base.join("plain");
    fs::create_dir_all(plain.join(".git")).unwrap();
    refused(&r, &plain);

    // A bare repository named `.git`, with a worktree linked to it: its parent is no checkout.
    let holder = base.join("holder");
    fs::create_dir_all(&holder).unwrap();
    real_git(
        &s,
        &[
            "clone",
            "-q",
            "--bare",
            s.to_str().unwrap(),
            holder.join(".git").to_str().unwrap(),
        ],
    );
    let bare_r = base.join("bare-r");
    real_git(
        &holder.join(".git"),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "bare-root",
            bare_r.to_str().unwrap(),
        ],
    );
    let why = refused(&bare_r, &holder);
    assert!(
        why.contains("bare repository") || why.contains("is-bare-repository"),
        "{why}"
    );

    // A main worktree whose `core.worktree` is relocated: git's toplevel is elsewhere.
    let (moved, moved_r) = main_and_linked(&base, "moved");
    let away = base.join("away");
    fs::create_dir_all(&away).unwrap();
    real_git(&moved, &["config", "core.worktree", away.to_str().unwrap()]);
    let why = refused(&moved_r, &moved);
    assert!(why.contains("its worktree is"), "{why}");
}
#[test]
fn test_brit_multibin_ingest_uses_canonical_sums_rcid() {
    let f = Fixture::new("brit");
    let r = f.release("a");
    assert!(r.cid.starts_with("bafyrei"));
    assert_eq!(r.cid, r.rcid);
    assert_eq!(r.bins.len(), 5);
    assert_eq!(r.bins["rakia"], r.bins["brit"]);
    assert!(f.store.verified(&r.cid));
    let bytes = fs::read(f.store.root.join(&r.cid).join("sums.cbor")).unwrap();
    assert_eq!(bytes[0], 0xa5);
    assert_eq!(&bytes[1..6], b"\x64brit");
    for name in r.bins.keys() {
        assert_eq!(
            f.store
                .root
                .join(&r.cid)
                .join(name)
                .metadata()
                .unwrap()
                .permissions()
                .mode()
                & 0o222,
            0
        );
    }
}
#[test]
fn test_rakia_alias_execs_brit_with_rakia_as_argv_zero() {
    let f = Fixture::new("brit");
    assert_eq!(
        f.registry.invoked(Path::new("/bin/rakia")).unwrap(),
        ("brit".into(), "brit".into())
    );
    // Actual argv[0] and non-UTF8 execution are asserted by tests/launcher.rs.
    let r = f.release("alias");
    f.head(&r);
    assert!(f
        .store
        .resolve(Some("brit"), None, &|_| None, true)
        .unwrap()
        .path
        .ends_with("brit"));
}
#[test]
fn test_session_pins_are_scoped_per_tool() {
    let a = Fixture::new("epr");
    let b = Fixture::new("brit");
    let ar = a.release("a");
    let br = b.release("b");
    a.head(&ar);
    b.head(&br);
    let i = identity("shared");
    assert_eq!(a.store.pin(&i, None, false, None).unwrap().cid, ar.cid);
    assert_eq!(b.store.pin(&i, None, false, None).unwrap().cid, br.cid);
}
fn brit_follow() -> Fixture {
    let f = Fixture::new("brit");
    let a = f.release("old");
    f.head(&a);
    f.state.lock().unwrap().head = "b".repeat(40);
    f
}
#[test]
fn test_brit_follow_refuses_unpublished_head() {
    let f = brit_follow();
    f.state.lock().unwrap().published = false;
    assert_eq!(
        f.store.follow(f.tmp.path(), None).unwrap_err().kind,
        "unpublished"
    );
    assert_eq!(f.state.lock().unwrap().judge_calls, 0);
}
#[test]
fn test_direct_brit_land_requires_witnessed_success_before_health() {
    let f = Fixture::new("brit");
    let r = f.release("a");
    f.state.lock().unwrap().verdict =
        Some(json!({"outcome":"pass","tier":"claimed","conclusion":"unreachable"}));
    assert_eq!(f.land(&r).unwrap_err().kind, "attestation-unreachable");
    assert!(f.store.head("current").is_none());
}
#[test]
fn test_brit_follow_refuses_unreachable_or_red_attestation_for_every_candidate_source() {
    for cached in [false, true] {
        for conclusion in ["unreachable", "failure"] {
            let f = brit_follow();
            let r = f.release("new");
            if !cached {
                fs::remove_dir_all(f.store.root.join(&r.cid)).unwrap();
            }
            f.state.lock().unwrap().verdict = Some(
                json!({"outcome":"pass","tier":if conclusion=="unreachable"{"claimed"}else{"witnessed"},"conclusion":conclusion}),
            );
            let e = f
                .store
                .follow(f.tmp.path(), Some(&f.path("new")))
                .unwrap_err();
            assert_eq!(
                e.kind,
                if conclusion == "unreachable" {
                    "attestation-unreachable"
                } else {
                    "attestation-refused"
                }
            );
            assert_ne!(f.store.head("current"), Some(r.cid));
        }
    }
}
#[test]
fn test_brit_follow_refuses_a_pin_that_does_not_descend() {
    let f = brit_follow();
    f.state.lock().unwrap().descended = false;
    assert_eq!(
        f.store.follow(f.tmp.path(), None).unwrap_err().kind,
        "non-descendant"
    );
    assert_eq!(f.state.lock().unwrap().judge_calls, 0);
}
#[test]
fn test_brit_follow_adopts_verified_fake_release() {
    let f = brit_follow();
    let r = f.release("new");
    assert_eq!(
        f.store.follow(f.tmp.path(), None).unwrap()["followed"],
        true
    );
    assert_eq!(f.store.head("current"), Some(r.cid));
    assert_eq!(f.state.lock().unwrap().judge_calls, 1);
}
#[test]
fn test_brit_follow_names_both_cures_when_no_bytes_source_exists() {
    let f = brit_follow();
    let e = f.store.follow(f.tmp.path(), None).unwrap_err();
    assert_eq!(e.kind, "bootstrap-unavailable");
    assert!(e.detail.contains("--closure"));
    assert!(e.detail.contains("status"));
    assert!(e.detail.contains("brit build offline failed"));
}
#[test]
fn test_brit_headless_bootstrap_requires_attestation_and_uses_the_same_release_source() {
    let f = Fixture::new("brit");
    let r = f.release("a");
    let result = f.store.bootstrap(f.tmp.path(), None).unwrap();
    assert_eq!(result.cid, r.cid);
    assert_eq!(f.state.lock().unwrap().judge_calls, 1);
    assert!(result
        .attestations
        .values()
        .any(|v| v["tier"] == "witnessed"));
}
#[test]
fn test_the_brit_registry_credential_prefers_the_cargo_token_then_npm_token() {
    assert!(source::registry_credential(&|_| None).is_empty());
    let e = source::registry_credential(&|k| (k == "NPM_TOKEN").then(|| " t0k ".into()));
    assert_eq!(
        e["CARGO_REGISTRIES_ELOHIM_TOKEN"].as_deref(),
        Some("Bearer t0k")
    );
    let e = source::registry_credential(&|k| match k {
        "NPM_TOKEN" => Some("npm".into()),
        "CARGO_REGISTRIES_ELOHIM_TOKEN" => Some("Bearer explicit".into()),
        _ => None,
    });
    assert_eq!(
        e["CARGO_REGISTRIES_ELOHIM_TOKEN"].as_deref(),
        Some("Bearer explicit")
    );
}
#[test]
fn test_a_daemon_follows_the_device_head_not_the_launching_session() {
    let f = Fixture::new("epr");
    let a = f.release("a");
    f.head(&a);
    f.store.pin(&identity("s"), None, false, None).unwrap();
    let b = f.release("b");
    f.head(&b);
    assert!(f.store.long_running(&["peer".into(), "serve".into()]));
    assert!(!f.store.long_running(&["peer".into(), "status".into()]));
    assert_eq!(
        f.store.resolve(None, None, &|_| None, true).unwrap().cid,
        Some(b.cid)
    );
    assert_eq!(
        f.store
            .resolve(None, Some(&identity("s")), &|_| None, true)
            .unwrap()
            .cid,
        Some(a.cid)
    );
}
#[test]
fn test_a_daemon_lease_is_owned_by_the_daemon_process() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    proc_entry(&f.path("proc"), 4242, 1, "epr", 777);
    let p = f
        .store
        .daemon_lease(&r.cid, 4242, &f.path("proc"))
        .unwrap()
        .unwrap();
    assert_eq!(p.owner_pid, Some(4242));
    assert_eq!(p.owner_start_time.as_deref(), Some("777"));
    assert!(f
        .store
        .daemon_lease(&r.cid, 9999, &f.path("proc"))
        .unwrap()
        .is_none());
}

#[test]
fn witnessed_attestation_is_cached_and_provisional_never_lands() {
    let f = Fixture::new("brit");
    let r = f.release("a");
    f.land(&r).unwrap();
    f.state.lock().unwrap().verdict = Some(json!({"conclusion":"unreachable"}));
    f.land(&r).unwrap();
    assert_eq!(f.state.lock().unwrap().judge_calls, 1);
    let b = f.release("b");
    let pin = f
        .store
        .pin(
            &identity("provisional"),
            Some(&b.cid),
            true,
            Some(f.tmp.path()),
        )
        .unwrap();
    assert!(pin.provisional);
    assert_eq!(f.store.head("current"), Some(r.cid));
    assert_eq!(f.land(&b).unwrap_err().kind, "attestation-unreachable");
}
#[test]
fn wrong_sum_and_old_cid_readers_refuse() {
    let f = Fixture::new("brit");
    f.release("a");
    fs::write(f.path("a/brit"), b"changed").unwrap();
    let e = f
        .store
        .ingest(
            &f.path("a"),
            &IngestOptions {
                source_commit: Some(f.commit()),
                tree_clean: Some(true),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert_eq!(e.kind, "checksums-mismatch");
    assert!(require_cid(&format!("sha256:{}", "a".repeat(64))).is_err());
}
#[test]
fn migration_is_idempotent_and_preserves_provenance_and_pins() {
    let mut f = Fixture::new("epr");
    // The current declaration ships a pair; historical releases and live pins
    // still refer to the single executable that was actually shipped.
    f.store.config.bins.push("bin-launch".into());
    let bytes = b"#!/bin/sh\nexit 0\n";
    let raw = eprfs_core::BlobCid::compute_raw(bytes);
    // The native release is addressed under the byte profile; the legacy `sha256:` label stays
    // external evidence under sha2.
    let native_cid = eprfs_core::BlobCid::compute_bytes(bytes);
    let old = format!(
        "sha256:{}",
        raw.as_cid()
            .hash()
            .digest()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    let dir = f.store.root.join(&old);
    atomic_bytes(&dir.join("epr"), bytes, 0o555).unwrap();
    let provenance = json!({"cid":old,"source_commit":"old-commit","tree_clean":true,"gate_run":"old-gate","ingested_at":"2026-01-01T00:00:00Z","custom":{"proof":"keep"}});
    atomic_json(&dir.join("record.json"), &provenance).unwrap();
    atomic_link(&f.store.root.join("current"), Path::new(&old)).unwrap();
    atomic_link(&f.store.root.join("previous"), Path::new(&old)).unwrap();
    atomic_json(
        &f.store.root.join("current.json"),
        &json!({"cid":old,"commit":"old-commit","previous":old}),
    )
    .unwrap();
    atomic_json(&f.store.root.join("sessions/s"),&json!({"cid":old,"session":"s","pinned_at":"2026-10-23T00:00:00Z","owner_pid":5,"owner_starttime":"123"})).unwrap();
    // An already-native release may have newer custody evidence than the old record.
    let native = f.store.root.join(native_cid.to_string());
    fs::create_dir_all(&native).unwrap();
    touch(&native.join(".used")).unwrap();
    let recent = fs::metadata(native.join(".used"))
        .unwrap()
        .modified()
        .unwrap();
    touch(&dir.join(".used")).unwrap();
    fs::File::open(dir.join(".used"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    // Inject termination at the release/session boundary. The retry must fence GC until complete.
    let crash = f
        .store
        .migrate_checkpoint(|| Err(Refusal::new("injected-crash", "after releases")))
        .unwrap_err();
    assert_eq!(crash.kind, "injected-crash");
    assert!(f.store.root.join("migration.pending").exists());
    assert_eq!(
        f.store
            .gc(&f.path("proc"), Some(u64::MAX))
            .unwrap_err()
            .kind,
        "migration-incomplete"
    );
    assert_eq!(
        read_json::<Value>(&f.store.root.join("sessions/s")).unwrap()["cid"],
        old
    );
    assert!(f.store.verified(&native_cid.to_string()));
    let first = f.store.migrate().unwrap();
    assert!(!f.store.root.join("migration.pending").exists());
    assert_eq!(
        fs::metadata(native.join(".used"))
            .unwrap()
            .modified()
            .unwrap(),
        recent
    );
    assert_eq!(f.store.migrate().unwrap(), first);
    let cid = native_cid.to_string();
    assert_eq!(f.store.head("current"), Some(cid.clone()));
    assert_eq!(f.store.head("previous"), Some(cid.clone()));
    assert!(f.store.verified(&cid));
    let r = f.store.record(&cid).unwrap();
    assert_eq!(r.provenance.gate_run.as_deref(), Some("old-gate"));
    assert_eq!(r.extra["legacyProvenance"], provenance);
    let p: Pin = read_json(&f.store.root.join("sessions/s")).unwrap();
    assert_eq!(p.cid, cid);
    assert_eq!(p.owner_start_time.as_deref(), Some("123"));
    // Once migration completes, a live pin alone retains the release beyond grace.
    for name in ["current", "previous", "current.json"] {
        fs::remove_file(f.store.root.join(name)).unwrap();
    }
    proc_entry(&f.path("proc"), 5, 1, "claude", 123);
    assert!(
        f.store.gc(&f.path("proc"), Some(u64::MAX)).unwrap()["removed"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(f.store.verified(&cid));
}
#[test]
fn no_session_gets_no_pin() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    let i = crate::session::resolve_with(&|_| None, Path::new("/absent"), 1, &Default::default());
    assert_eq!(
        f.store
            .resolve(None, Some(&i), &|_| None, true)
            .unwrap()
            .source,
        "current"
    );
    assert!(!f.store.root.join("sessions").exists());
}
#[test]
fn status_schema_contract() {
    let schema: Value = serde_json::from_str(include_str!(
        "../../../../sdk/schemas/v1/views/bin-status.schema.json"
    ))
    .unwrap();
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    let status = serde_json::to_value(
        f.store
            .status(&identity("s"), None, false, &|_| None)
            .unwrap(),
    )
    .unwrap();
    let object = status.as_object().unwrap();
    assert_eq!(
        object.len(),
        schema["properties"].as_object().unwrap().len()
    );
    for key in schema["required"].as_array().unwrap() {
        assert!(object.contains_key(key.as_str().unwrap()));
    }
    for (key, value) in object {
        let kind = if value.is_null() {
            "null"
        } else if value.is_string() {
            "string"
        } else if value.is_boolean() {
            "boolean"
        } else if value.is_array() {
            "array"
        } else {
            panic!("unexpected view type")
        };
        let declared = &schema["properties"][key]["type"];
        assert!(
            declared == kind
                || declared
                    .as_array()
                    .is_some_and(|a| a.contains(&json!(kind))),
            "{key}"
        );
    }
    let release = &status["candidates"][0];
    let release_schema: Value = serde_json::from_str(include_str!(
        "../../../../sdk/schemas/v1/views/bin-release.schema.json"
    ))
    .unwrap();
    for key in release_schema["required"].as_array().unwrap() {
        assert!(release.get(key.as_str().unwrap()).is_some(), "{key}");
    }
    assert_eq!(release["cid"], r.cid);
    assert!(release.get("source_commit").is_none());
    assert_eq!(status["verifiedCurrent"], true);
}

#[test]
fn session_keys_cannot_escape_or_collide() {
    let f = Fixture::new("epr");
    for key in [".", "..", "../outside", "/absolute", "a/b", "a_b"] {
        let path = f.store.pin_path(key).unwrap();
        assert_eq!(path.parent(), Some(f.store.root.join("sessions").as_path()));
        assert!(!matches!(
            path.file_name().unwrap().to_str(),
            Some("." | "..")
        ));
    }
    assert_ne!(
        f.store.pin_path("a/b").unwrap(),
        f.store.pin_path("a_b").unwrap()
    );
}

#[test]
fn migration_renames_unsafe_and_long_session_keys() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    for (old_name, key) in [("unsafe", "x/y".to_owned()), ("long", "x".repeat(300))] {
        let old = f.store.root.join("sessions").join(old_name);
        atomic_json(
            &old,
            &json!({"cid": r.cid, "session": key, "pinned_at": "2026-10-23T00:00:00Z"}),
        )
        .unwrap();
        f.store.migrate().unwrap();
        assert!(!old.exists());
        let pin: Value = read_json(&f.store.pin_path(&key).unwrap()).unwrap();
        assert_eq!(pin["session"], key);
        assert_eq!(pin["cid"], r.cid);
        assert!(f.store.migrate().is_ok());
    }
}

#[test]
fn install_preserves_plain_persistent_bin_as_candidate() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    atomic_bytes(&f.path("bin/epr"), b"persistent plain", 0o755).unwrap();
    atomic_bytes(&f.path("cargo-bin/epr"), b"destination plain", 0o755).unwrap();
    let result = f.install().unwrap();
    let persistent = Path::new(result["persistentAdopted"]["epr"].as_str().unwrap());
    let destination = Path::new(result["adopted"]["epr"].as_str().unwrap());
    assert_ne!(persistent, destination);
    assert_eq!(fs::read(persistent).unwrap(), b"persistent plain");
    assert_eq!(fs::read(destination).unwrap(), b"destination plain");
}

const RETIRED_SHIM: &[u8] = b"#!/bin/sh\nexec python3 -I /store/bin/epr_store.py exec -- \"$@\"\n";

#[test]
fn install_retires_a_plain_shim_that_cannot_identify_itself() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    atomic_bytes(&f.path("bin/epr"), RETIRED_SHIM, 0o755).unwrap();
    let result = f.install().unwrap();
    assert!(result["persistentAdopted"].get("epr").is_none());
    let retired = result["retired"].as_object().unwrap();
    assert_eq!(retired.len(), 1);
    let kept = Path::new(retired.values().next().unwrap().as_str().unwrap());
    assert_eq!(fs::read(kept).unwrap(), RETIRED_SHIM);
    assert!(f.path("bin/epr").is_symlink());
}

#[test]
fn a_failed_install_restores_a_retired_shim_byte_for_byte() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    atomic_bytes(&f.path("bin/epr"), RETIRED_SHIM, 0o755).unwrap();
    f.state.lock().unwrap().install_fail = true;
    assert!(f.install().is_err());
    assert!(!f.path("bin/epr").is_symlink());
    assert_eq!(fs::read(f.path("bin/epr")).unwrap(), RETIRED_SHIM);
}

#[test]
fn brit_build_tries_offline_then_anonymous_then_credentials() {
    for token in [None, Some("test-secret")] {
        let f = Fixture::new("brit");
        let mut attempts = Vec::new();
        let result =
            f.store
                .build_release(f.tmp.path(), &f.commit(), "test", &mut attempts, &|key| {
                    (key == "NPM_TOKEN")
                        .then(|| token.map(str::to_owned))
                        .flatten()
                });
        assert!(result.is_err());
        let state = f.state.lock().unwrap();
        let builds: Vec<_> = state
            .calls
            .iter()
            .filter(|c| c.program == "cargo" && c.args[0] == "build")
            .collect();
        assert_eq!(builds.len(), if token.is_some() { 3 } else { 2 });
        assert!(builds[0].args.iter().any(|a| a == "--offline"));
        assert!(!builds[1].args.iter().any(|a| a == "--offline"));
        for build in &builds[..2] {
            assert_eq!(build.env["CARGO_REGISTRIES_ELOHIM_TOKEN"], None);
            assert_eq!(build.env["NPM_TOKEN"], None);
        }
        if token.is_some() {
            assert_eq!(
                builds[2].env["CARGO_REGISTRIES_ELOHIM_TOKEN"].as_deref(),
                Some("Bearer test-secret")
            );
        }
        assert!(attempts.iter().all(|a| !a.contains("test-secret")));
    }
}

/// A build that runs out of its bound is not a compile error: each stage's line says so, with
/// the bound, the shared build target and the command that reuses it. A failed build still says
/// failed.
#[test]
fn a_brit_build_that_runs_out_of_its_bound_says_so_and_how_to_reuse_its_artifacts() {
    for timeout in [true, false] {
        let f = Fixture::new("brit");
        f.state.lock().unwrap().build_timeout = timeout;
        let mut attempts = Vec::new();
        assert!(f
            .store
            .build_release(f.tmp.path(), &f.commit(), "test", &mut attempts, &|key| {
                (key == "NPM_TOKEN").then(|| "test-secret".into())
            })
            .is_err());
        let target = format!("brit-follow/{}", &f.commit()[..12]);
        for stage in ["offline", "anonymous", "authenticated"] {
            let line = attempts
                .iter()
                .find(|a| a.starts_with(&format!("brit build {stage} ")))
                .unwrap_or_else(|| panic!("the {stage} attempt has a line: {attempts:?}"));
            if timeout {
                assert!(line.contains("ran out of its 1800 s bound"), "{line}");
                assert!(line.contains(&target), "{line}");
                assert!(line.contains("same repository and store options"), "{line}");
                assert!(line.contains("`epr bin follow --tool brit`"), "{line}");
                assert!(line.contains("`epr bin bootstrap --tool brit`"), "{line}");
                assert!(!line.contains("failed"), "{line}");
            } else {
                assert!(
                    line.starts_with(&format!("brit build {stage} failed")),
                    "{line}"
                );
                assert!(!line.contains("bound"), "{line}");
            }
        }
    }
}

#[test]
fn explicit_offline_mode_never_attempts_network_build_or_download() {
    let f = Fixture::new("brit");
    let mut attempts = Vec::new();
    assert!(f
        .store
        .build_release(f.tmp.path(), &f.commit(), "test", &mut attempts, &|key| {
            (key == "CARGO_NET_OFFLINE").then(|| "true".into())
        })
        .is_err());
    let state = f.state.lock().unwrap();
    assert_eq!(
        state
            .calls
            .iter()
            .filter(|c| c.program == "cargo" && c.args[0] == "build")
            .count(),
        1
    );
    assert!(!state.calls.iter().any(|c| c.program == "gh"));
}

#[test]
fn missing_launcher_does_not_hide_shadows_and_only_build_links_are_repairable() {
    let f = Fixture::new("epr");
    fs::create_dir_all(f.path("stale")).unwrap();
    symlink("/tmp/eprfs-gate-target/debug/epr", f.path("stale/epr")).unwrap();
    let rows = f.store.shadows(&f.path("stale").display().to_string());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["superseded"], true);
}

#[test]
fn install_never_overwrites_an_unrelated_destination_symlink() {
    let f = Fixture::new("epr");
    let release = f.release("a");
    f.head(&release);
    fs::create_dir_all(f.path("cargo-bin")).unwrap();
    symlink("/unrelated/epr", f.path("cargo-bin/epr")).unwrap();
    assert_eq!(f.install().unwrap_err().kind, "path-shadow");
    assert_eq!(
        fs::read_link(f.path("cargo-bin/epr")).unwrap(),
        Path::new("/unrelated/epr")
    );
}

#[test]
fn running_daemon_identity_and_gc_follow_live_process_not_session_or_head() {
    let f = Fixture::new("epr");
    let r = f.release("daemon");
    f.head(&r);
    let proc = f.path("proc");
    proc_entry(&proc, 4242, 1, "epr", 777);
    f.store
        .record_running_daemon(&f.store.root.join(&r.cid).join("epr"), 4242, &proc, None)
        .unwrap();
    let live = f.store.live_daemons(&proc).unwrap();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].running_cid.as_deref(), Some(r.cid.as_str()));
    assert_eq!(live[0].source.as_deref(), Some("current"));
    fs::remove_file(f.store.root.join("current")).unwrap();
    fs::remove_file(f.store.root.join("current.json")).unwrap();
    // After head removal, only the live process retains these bytes beyond grace.
    let result = f.store.gc(&proc, Some(4_000_000_000)).unwrap();
    assert!(result["kept"].as_array().unwrap().contains(&json!(r.cid)));
    proc_entry(&proc, 4242, 1, "reused-pid", 778);
    assert!(f.store.live_daemons(&proc).unwrap().is_empty());
    let result = f.store.gc(&proc, Some(4_000_000_000)).unwrap();
    assert!(result["removed"]
        .as_array()
        .unwrap()
        .contains(&json!(r.cid)));
}

#[test]
fn land_refuses_unpublished_initial_forward_and_revert() {
    for mode in ["initial", "forward", "revert"] {
        let f = Fixture::new("epr");
        if mode != "initial" {
            let old = f.release("old");
            f.head(&old);
            f.state.lock().unwrap().head = "b".repeat(40);
        }
        let next = f.release("next");
        f.state.lock().unwrap().published = false;
        let before = f.store.head("current");
        let error = f
            .store
            .land(
                &next.cid,
                &f.commit(),
                f.tmp.path(),
                if mode == "revert" {
                    Transition::Revert
                } else {
                    Transition::Forward
                },
            )
            .unwrap_err();
        assert_eq!(error.kind, "unpublished", "{mode}");
        assert_eq!(f.store.head("current"), before);
    }
}

#[test]
fn direct_daemon_refuses_unverified_and_noncurrent_bytes() {
    let f = Fixture::new("epr");
    proc_entry(&f.path("proc"), 4242, 1, "epr", 900);
    let unverified = f.path("unverified");
    fs::write(&unverified, b"unverified").unwrap();
    assert_eq!(
        f.store
            .record_running_daemon(&unverified, 4242, &f.path("proc"), None)
            .unwrap_err()
            .kind,
        "daemon-release-unverified"
    );
    let old = f.release("old");
    let current = f.release("current");
    f.head(&current);
    assert_eq!(
        f.store
            .record_running_daemon(
                &f.store.root.join(&old.cid).join("epr"),
                4242,
                &f.path("proc"),
                None
            )
            .unwrap_err()
            .kind,
        "daemon-not-current"
    );
    assert!(f.store.live_daemons(&f.path("proc")).unwrap().is_empty());
}

#[test]
fn source_closure_cid_covers_sorted_path_dependencies() {
    let f = Fixture::new("epr");
    f.state.lock().unwrap().metadata = Some(json!({"packages":[
        {"source":null,"manifest_path":f.path("z-external/Cargo.toml")},
        {"source":null,"manifest_path":f.path("a-external/Cargo.toml")}
    ]}));
    let state = f.store.source_state(f.tmp.path()).unwrap();
    let closure = state["closure"].as_array().expect("native source closure");
    assert_eq!(
        closure
            .iter()
            .map(|p| p["path"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "a-external",
            "elohim/eprfs",
            "genesis/orchestrator/manifests/runtime/workspace-device.manifest.json",
            "z-external"
        ]
    );
    let lines = format!(
        "a-external\t{0}\nelohim/eprfs\t{0}\ngenesis/orchestrator/manifests/runtime/workspace-device.manifest.json\t{0}\nz-external\t{0}\n",
        f.commit()
    );
    assert_eq!(
        state["closureCid"],
        BlobCid::compute_bytes(lines.as_bytes()).to_string()
    );
}

#[test]
fn direct_daemon_candidate_requires_exact_declared_path_and_records_source() {
    let f = Fixture::new("epr");
    let proc = f.path("proc");
    proc_entry(&proc, 4242, 1, "epr", 777);
    let executable = f.path("candidate");
    fs::write(&executable, b"candidate bytes").unwrap();
    fs::copy(&executable, f.path("other")).unwrap();
    assert_eq!(
        f.store
            .record_running_daemon(&executable, 4242, &proc, Some(&f.path("other")))
            .unwrap_err()
            .kind,
        "daemon-release-unverified"
    );
    f.store
        .record_running_daemon(&executable, 4242, &proc, Some(&executable))
        .unwrap();
    let leases = f.store.live_daemons(&proc).unwrap();
    assert_eq!(leases[0].source.as_deref(), Some("candidate"));
    assert_eq!(leases[0].running_cid, Some(file_cid(&executable).unwrap()));
}

#[test]
fn source_state_schema_contract() {
    let schema: Value = serde_json::from_str(include_str!(
        "../../../../sdk/schemas/v1/views/source-state.schema.json"
    ))
    .unwrap();
    for tool in ["epr", "brit"] {
        let f = Fixture::new(tool);
        let value = f.store.source_state(f.tmp.path()).unwrap();
        for key in schema["required"].as_array().unwrap() {
            assert!(value.get(key.as_str().unwrap()).is_some());
        }
        assert_eq!(
            value.as_object().unwrap().len(),
            schema["properties"].as_object().unwrap().len()
        );
        assert!(value["head"].is_string());
        assert!(value["clean"].is_boolean());
        assert!(value["status"].is_string());
        let closure = value["closure"].as_array().unwrap();
        assert!(!closure.is_empty());
        let mut lines = String::new();
        let mut previous = None;
        for row in closure {
            assert_eq!(row.as_object().unwrap().len(), 2);
            let path = row["path"].as_str().unwrap();
            let tree = row["tree"].as_str().unwrap();
            assert!(previous.is_none_or(|prev| prev < path));
            assert_eq!(tree.len(), 40);
            assert!(tree.bytes().all(|b| b.is_ascii_hexdigit()));
            previous = Some(path);
            lines.push_str(&format!("{path}\t{tree}\n"));
        }
        assert_eq!(
            value["closureCid"],
            BlobCid::compute_bytes(lines.as_bytes()).to_string()
        );
    }
}

#[test]
fn land_accepts_either_local_or_remote_published_ref() {
    for reference in ["refs/heads/dev", "refs/remotes/origin/dev"] {
        let f = Fixture::new("epr");
        f.state.lock().unwrap().published_ref = Some(reference.into());
        let candidate = f.release("published");
        f.land(&candidate).unwrap();
        assert_eq!(f.store.head("current"), Some(candidate.cid));
    }
}

#[test]
fn direct_daemon_rehashes_current_release_before_admission() {
    let f = Fixture::new("epr");
    let r = f.release("current");
    f.head(&r);
    let executable = f.path("running-copy");
    let stored = f.store.root.join(&r.cid).join("epr");
    fs::copy(&stored, &executable).unwrap();
    fs::set_permissions(&stored, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&stored, b"corrupted store").unwrap();
    let proc = f.path("proc");
    proc_entry(&proc, 4242, 1, "epr", 777);
    assert_eq!(
        f.store
            .record_running_daemon(&executable, 4242, &proc, None)
            .unwrap_err()
            .kind,
        "daemon-release-unverified"
    );
    assert!(f.store.live_daemons(&proc).unwrap().is_empty());
}

#[test]
fn f2_observational_status_never_locks_or_publishes() {
    fn snapshot(root: &Path) -> BTreeMap<PathBuf, (std::time::SystemTime, Vec<u8>)> {
        let meta = root.symlink_metadata().unwrap();
        let bytes = if meta.file_type().is_symlink() {
            fs::read_link(root)
                .unwrap()
                .to_string_lossy()
                .as_bytes()
                .to_vec()
        } else if meta.is_file() {
            fs::read(root).unwrap()
        } else {
            Vec::new()
        };
        let mut rows = BTreeMap::from([(root.to_owned(), (meta.modified().unwrap(), bytes))]);
        if meta.is_dir() {
            for entry in fs::read_dir(root).unwrap() {
                rows.extend(snapshot(&entry.unwrap().path()));
            }
        }
        rows
    }
    let f = Fixture::new("epr");
    let r = f.release("a");
    f.head(&r);
    fs::set_permissions(f.store.root(), fs::Permissions::from_mode(0o555)).unwrap();
    let _lock = Lock::acquire(f.store.root(), Duration::from_millis(20)).unwrap();
    let before = snapshot(f.store.root());
    let start = std::time::Instant::now();
    let status = f
        .store
        .status(&identity("observer"), None, false, &|_| None)
        .unwrap();
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(status.source, "current");
    assert_eq!(snapshot(f.store.root()), before);
    assert!(!f.store.root.join("sessions").exists());
    fs::set_permissions(f.store.root(), fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn f2_atomic_head_record_repairs_torn_links() {
    let f = Fixture::new("epr");
    let old = f.release("old");
    f.land(&old).unwrap();
    let next = f.release("next");
    // Crash cut: authoritative record has committed, derived links have not.
    atomic_json(
        &f.store.root.join("current.json"),
        &json!({"cid":next.cid,"commit":f.commit(),"previous":old.cid}),
    )
    .unwrap();
    assert_eq!(f.store.head("current"), Some(next.cid.clone()));
    let status = serde_json::to_value(
        f.store
            .status(&identity("observer"), None, false, &|_| None)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(status["headRepairNeeded"], true);
    f.store
        .status(&identity("repair"), None, true, &|_| None)
        .unwrap();
    assert_eq!(
        read_link(&f.store.root.join("current")),
        Some(next.cid.clone())
    );
    assert_eq!(read_link(&f.store.root.join("previous")), Some(old.cid));
    f.land(&next).unwrap();
}

#[test]
fn f2_interrupted_migration_fences_gc_pins_and_land() {
    let f = Fixture::new("epr");
    let r = f.release("converted");
    f.head(&r);
    let pin = json!({"cid":"sha256:legacy","session":"live","owner_pid":5,"owner_starttime":"123"});
    atomic_json(&f.store.root.join("sessions/live"), &pin).unwrap();
    atomic_json(
        &f.store.root.join("migration.pending"),
        &json!({"version":1}),
    )
    .unwrap();
    let err = f
        .store
        .gc(Path::new("/absent"), Some(u64::MAX))
        .unwrap_err();
    assert_eq!(err.kind, "migration-incomplete");
    assert!(err.detail.contains("epr bin migrate"));
    assert_eq!(
        read_json::<Value>(&f.store.root.join("sessions/live")).unwrap(),
        pin
    );
    assert!(f.store.verified(&r.cid));
    assert_eq!(
        f.store
            .pin(&identity("new"), None, false, None)
            .unwrap_err()
            .kind,
        "migration-incomplete"
    );
    assert_eq!(f.land(&r).unwrap_err().kind, "migration-incomplete");
}

#[test]
fn f2_cache_bootstrap_preserves_older_provenance_without_cargo() {
    let f = Fixture::new("epr");
    let r = f.release("older");
    let old = f.commit();
    f.state.lock().unwrap().head = "b".repeat(40);
    f.state.lock().unwrap().calls.clear();
    let landed = f.store.bootstrap(f.tmp.path(), None).unwrap();
    assert_eq!(landed.cid, r.cid);
    assert_eq!(landed.extra["source"], "cache");
    assert_eq!(
        read_json::<Value>(&f.store.root.join("current.json")).unwrap()["commit"],
        old
    );
    assert!(!f
        .state
        .lock()
        .unwrap()
        .calls
        .iter()
        .any(|c| c.program == "cargo"));
}

#[test]
fn f2_closure_requires_and_preserves_its_own_provenance() {
    let f = Fixture::new("epr");
    let r = f.release("closure");
    let old = f.commit();
    f.state.lock().unwrap().head = "b".repeat(40);
    let options = IngestOptions {
        repo: Some(f.tmp.path().into()),
        source_commit: Some(f.commit()),
        tree_clean: Some(true),
        closure: true,
        ..Default::default()
    };
    fs::remove_file(f.path("closure/release.json")).unwrap();
    assert_eq!(
        f.store
            .ingest(&f.path("closure"), &options)
            .unwrap_err()
            .kind,
        "closure-provenance-missing"
    );
    atomic_json(&f.path("closure/release.json"), &r).unwrap();
    let imported = f.store.ingest(&f.path("closure"), &options).unwrap();
    assert!(imported.annotations.is_none());
    assert!(imported.source(&f.commit()).is_none());
    assert!(imported.source(&old).is_some());
    assert_eq!(f.land(&imported).unwrap_err().kind, "commit-mismatch");
}

#[test]
fn f2_deadline_includes_descendant_pipe_drain() {
    let spec = CommandSpec {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), "sleep 3 & exit 0".into()],
        cwd: None,
        env: BTreeMap::new(),
        timeout: Duration::from_millis(100),
        running_clock: None,
    };
    let result = SystemRunner.run(&spec);
    assert_eq!(result.unwrap_err().kind, "command-timeout");
}

#[test]
fn identity_retries_etxtbsy_then_succeeds() {
    let f = Fixture::new("epr");
    let release = f.release("identity-retry");
    {
        let mut state = f.state.lock().unwrap();
        state.calls.clear();
        state.identity_spawn_errno = Some(libc::ETXTBSY);
        state.identity_spawn_failures = 3;
    }

    let version = f
        .store
        .identity(&f.path("identity-retry"), &release.cid, &f.commit())
        .unwrap();

    assert_eq!(version.as_deref(), Some("fixture"));
    assert_eq!(f.state.lock().unwrap().calls.len(), 4);
}

#[test]
fn identity_stops_retrying_etxtbsy_inside_budget() {
    let f = Fixture::new("epr");
    let release = f.release("identity-busy");
    {
        let mut state = f.state.lock().unwrap();
        state.calls.clear();
        state.identity_spawn_errno = Some(libc::ETXTBSY);
        state.identity_spawn_failures = usize::MAX;
    }
    let refusal = f
        .store
        .identity(&f.path("identity-busy"), &release.cid, &f.commit())
        .unwrap_err();

    assert_eq!(refusal.kind, "identity-failed");
    assert!(
        refusal.detail.contains("after 4 ETXTBSY retries"),
        "{}",
        refusal.detail
    );
    assert_eq!(f.state.lock().unwrap().calls.len(), 5);
}

#[test]
fn identity_does_not_retry_other_spawn_errors() {
    let f = Fixture::new("epr");
    let release = f.release("identity-denied");
    {
        let mut state = f.state.lock().unwrap();
        state.calls.clear();
        state.identity_spawn_errno = Some(libc::EACCES);
        state.identity_spawn_failures = usize::MAX;
    }

    let refusal = f
        .store
        .identity(&f.path("identity-denied"), &release.cid, &f.commit())
        .unwrap_err();

    assert_eq!(refusal.kind, "identity-failed");
    assert!(!refusal.detail.contains("ETXTBSY"), "{}", refusal.detail);
    assert_eq!(f.state.lock().unwrap().calls.len(), 1);
}

/// Row 159: the pids a candidate script appended to `file`, one per started run.
fn started_pids(file: &Path) -> Vec<i32> {
    fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

/// Row 159: a third party that stops the candidate while its runner keeps ticking. The
/// process group of the first run that appends its pid to `pids` (the runner makes the run
/// its group's leader) is SIGSTOPped as soon as it is seen and, with a `hold`, SIGCONTed that
/// long after. The thread ends once it has done so, or after a minute.
fn stop_first_run(pids: PathBuf, hold: Option<Duration>) -> std::thread::JoinHandle<bool> {
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while std::time::Instant::now() < deadline {
            if let Some(&pid) = started_pids(&pids).first() {
                // SAFETY: a signal to the group this test's candidate leads.
                unsafe { libc::kill(-pid, libc::SIGSTOP) };
                if let Some(hold) = hold {
                    std::thread::sleep(hold);
                    // SAFETY: as above; a group the runner already killed answers ESRCH.
                    unsafe { libc::kill(-pid, libc::SIGCONT) };
                }
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    })
}

/// Row 159: write a candidate script and wait out ETXTBSY on it before any run counts, as
/// `tests/launcher.rs` `settle_exec` does: a sibling test thread that forks while the write
/// descriptor is open holds it until that child execs. The `--settle` probe exits at once
/// and appends no pid.
fn settled_script(path: &Path, body: &str) {
    let text = format!("#!/bin/sh\n[ \"$1\" = --settle ] && exit 0\n{body}");
    atomic_bytes(path, text.as_bytes(), 0o755).unwrap();
    for _ in 0..200 {
        match std::process::Command::new(path).arg("--settle").status() {
            Err(error) if error.raw_os_error() == Some(libc::ETXTBSY) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => return,
        }
    }
    panic!("{} stayed busy for a second", path.display());
}

/// Row 159: a candidate script body. Each run appends its pid to `pids` and counts the runs
/// so far with shell builtins alone; from run `hold_from` on it runs `hold` before it answers,
/// as a brit release whose source HEAD is the fixture's.
fn candidate_script(pids: &Path, hold_from: usize, hold: &str) -> String {
    format!(
        "echo $$ >> '{pids}'\n\
         n=0; while read -r _; do n=$((n+1)); done < '{pids}'\n\
         if [ \"$n\" -ge {hold_from} ]; then {hold}; fi\n\
         echo brit fixture\n\
         echo 'source HEAD: {head}'\n",
        pids = pids.display(),
        head = "a".repeat(40),
    )
}

/// Row 159: a hold that busy-waits with shell builtins alone, forking nothing (the candidate
/// stays alone in its process group), until `go` exists.
fn until_exists(go: &Path) -> String {
    format!("while [ ! -e '{}' ]; do :; done", go.display())
}

/// Row 159: a brit store over the real `SystemRunner`, with a short running budget and wall
/// ceiling for `--version`.
fn identity_store(root: &Path, budget: Duration, ceiling: Duration) -> Store {
    let registry: Registry =
        serde_json::from_value(json!({"version":1,"tools":{"brit":{"bins":["brit"]}}})).unwrap();
    Store::new(root, "brit", &registry)
        .unwrap()
        .with_identity_clock(budget, ceiling)
}

/// Row 159: the fixture's fake external boundary, except that a candidate's `--version` runs
/// for real, so landing's health check runs the real identity.
struct RealVersion(Fake);
impl Runner for RealVersion {
    fn run(&self, c: &CommandSpec) -> Result<CommandOutput> {
        if c.args == ["--version"] {
            SystemRunner.run(c)
        } else {
            self.0.run(c)
        }
    }

    fn run_with_spawn_error(
        &self,
        c: &CommandSpec,
    ) -> std::result::Result<CommandOutput, CommandError> {
        if c.args == ["--version"] {
            SystemRunner.run_with_spawn_error(c)
        } else {
            self.0.run_with_spawn_error(c)
        }
    }
}

/// Row 159: the fixture's brit store with [`RealVersion`] and a short identity clock.
fn real_version_store(f: &Fixture, budget: Duration, ceiling: Duration) -> Store {
    let fake = Fake {
        root: f.tmp.path().into(),
        state: f.state.clone(),
        tool: "brit".into(),
    };
    Store::new(&f.store.root, "brit", &f.registry)
        .unwrap()
        .with_runner(Arc::new(RealVersion(fake)))
        .with_identity_clock(budget, ceiling)
}

/// Row 159: ingest a brit release whose `brit` is `script`, its other bins stubs.
fn release_running(f: &Fixture, store: &Store, script: &str) -> Release {
    let source = f.path("candidate-release");
    fs::create_dir_all(&source).unwrap();
    let mut sums = BTreeMap::new();
    for (index, name) in store.config.bins.iter().enumerate() {
        let text = if index == 0 {
            script.to_owned()
        } else {
            format!("#!/bin/sh\n# {name}\nexit 0\n")
        };
        atomic_bytes(&source.join(name), text.as_bytes(), 0o755).unwrap();
        sums.insert(name.clone(), file_cid(&source.join(name)).unwrap());
    }
    for (alias, target) in &store.config.aliases {
        sums.insert(alias.clone(), sums[target].clone());
    }
    atomic_bytes(
        &source.join("sums.cbor"),
        &sums_manifest(&sums).unwrap(),
        0o444,
    )
    .unwrap();
    store
        .ingest(
            &source,
            &IngestOptions {
                source_commit: Some(f.commit()),
                tree_clean: Some(true),
                gate_run: Some("test".into()),
                ..Default::default()
            },
        )
        .unwrap()
}

/// Row 159: the charge this thread's last running-clock run finished with.
fn last_charge() -> super::source::RunningCharge {
    super::source::LAST_CHARGE
        .with(|last| last.borrow_mut().take())
        .expect("a running-clock run on this thread")
}

/// Row 159: the time a refusal's detail reports as not charged.
fn not_charged_ms(detail: &str) -> u64 {
    let (before, _) = detail
        .split_once(" ms not charged")
        .unwrap_or_else(|| panic!("no uncharged time in: {detail}"));
    before.rsplit(' ').next().unwrap().parse().unwrap()
}

/// Row 159: the running budget and the hold of the freeze tests.
const ROW159_BUDGET: Duration = Duration::from_millis(1000);
const ROW159_HOLD: Duration = Duration::from_millis(1500);
/// Row 159: the test this binary re-executes as a runner process, so the runner can be
/// frozen with its candidate as io-guard freezes them, without freezing the test driving it.
const ROW159_RUNNER_TEST: &str = "bin_store::tests::row159_runner_process";

/// Row 159: the runner process. It does nothing unless ROW159_RUNNER describes its run: the
/// candidate's identity, or (`land`) ingest then landing of a release running it. It prints
/// the outcome and the last running-clock charge after `ROW159 ` (the harness may print the
/// test's name before it on the same line).
#[test]
fn row159_runner_process() {
    let Ok(config) = std::env::var("ROW159_RUNNER") else {
        return;
    };
    let config: Value = serde_json::from_str(&config).unwrap();
    let dir = PathBuf::from(config["dir"].as_str().unwrap());
    let ms = |key: &str| Duration::from_millis(config[key].as_u64().unwrap());
    let (budget, ceiling) = (ms("budget_ms"), ms("ceiling_ms"));
    super::source::TICK_MARK.set(dir.join("tick")).unwrap();
    if config["ignore_sigchld"] == true {
        // SAFETY: sets this re-executed runner process's SIGCHLD to ignored before any run, as
        // a parent that ignores it would hand it down across exec.
        unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
    }
    let outcome = if config["land"] == true {
        let f = Fixture::new("brit");
        let store = real_version_store(&f, budget, ceiling);
        let script = fs::read_to_string(dir.join("candidate.sh")).unwrap();
        let release = release_running(&f, &store, &script);
        store
            .land(&release.cid, &f.commit(), f.tmp.path(), Transition::Forward)
            .map(|landed| landed.version)
    } else {
        identity_store(&dir.join("store"), budget, ceiling).identity(
            &dir.join("candidate"),
            "unused",
            "fixture",
        )
    };
    let charge = last_charge();
    // SAFETY: an all-zero sigaction is a valid value, and sigaction only writes into it.
    let mut sigchld: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: a null new action only reads the current one.
    unsafe { libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut sigchld) };
    let report = json!({
        "sigchld_ignored_after": sigchld.sa_sigaction == libc::SIG_IGN,
        "version": outcome.as_ref().ok().cloned().flatten(),
        "refusal": outcome.as_ref().err().map(|r| json!({"kind": r.kind, "detail": r.detail})),
        "charged_ms": u64::try_from(charge.charged.as_millis()).unwrap(),
        "uncharged_ms": u64::try_from(charge.uncharged.as_millis()).unwrap(),
        "gaps": charge.gaps.iter().map(|(seen, _)| format!("{seen:?}")).collect::<Vec<_>>(),
        "gap_others_ns": charge
            .gaps
            .iter()
            .map(|(_, others)| others.map(|ran| u64::try_from(ran.as_nanos()).unwrap()))
            .collect::<Vec<_>>(),
    });
    println!("ROW159 {report}");
}

/// Row 159: how the end of an io-guard pause reaches the runner and its candidate.
#[derive(Clone, Copy)]
enum Resume {
    /// io-guard's order: the candidate is continued first and exits while the runner is
    /// still stopped, so the runner finds its exit and no stop or continue (elohim-58's race).
    CandidateExitsFirst,
    /// Both are continued at once and the candidate is still running when the runner ticks,
    /// so the runner collects its continue.
    Together,
}

fn signal(pid: i32, signal: libc::c_int) {
    // SAFETY: kill has no memory preconditions; the pids signalled are this test's runner
    // process and the candidate that runner spawned.
    unsafe { libc::kill(pid, signal) };
}

fn proc_state(pid: i32) -> Option<char> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    text.rsplit_once(')')?.1.trim_start().chars().next()
}

fn wait_for_state(pid: i32, state: char) {
    for _ in 0..2000 {
        if proc_state(pid) == Some(state) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{pid} never reached state {state}: {:?}", proc_state(pid));
}

/// Row 159: on a failed freeze test, leave nothing stopped or spinning: the candidate's hold
/// is released, both are continued, and the runner is killed.
struct Thaw {
    runner: Option<std::process::Child>,
    candidate: Option<i32>,
    child: Option<i32>,
    go: PathBuf,
}
impl Drop for Thaw {
    fn drop(&mut self) {
        let _ = fs::write(&self.go, "");
        if let Some(child) = self.child {
            signal(child, libc::SIGKILL);
        }
        if let Some(candidate) = self.candidate {
            signal(candidate, libc::SIGCONT);
        }
        if let Some(mut runner) = self.runner.take() {
            signal(runner.id() as i32, libc::SIGCONT);
            let _ = runner.kill();
            let _ = runner.wait();
        }
    }
}

/// Row 159: reproduce an io-guard pause. A runner process (this binary, re-executed) runs the
/// candidate. Once the candidate's run `hold_from` has started, the runner and then the
/// candidate are stopped, as io-guard stops a tree root first; both are held for
/// [`ROW159_HOLD`], longer than the running budget, then resumed as `resume` says. Returns
/// the runner's report.
fn freeze_runner_with_candidate(land: bool, hold_from: usize, resume: Resume) -> Value {
    freeze_runner_with_candidate_and_child(land, hold_from, resume, false)
}

/// Row 159: [`freeze_runner_with_candidate`], where with `child` the held run first starts a
/// child in its process group (a `sleep` that outlives it, its output elsewhere) that is still
/// alive at the gap's end. The child is stopped after the candidate and continued before it,
/// in io-guard's order. The report then also says whether the child was alive afterwards.
fn freeze_runner_with_candidate_and_child(
    land: bool,
    hold_from: usize,
    resume: Resume,
    child: bool,
) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let pids = dir.path().join("pids");
    let go = dir.path().join("go");
    let child_pid = dir.path().join("child");
    let hold = if child {
        format!(
            "sleep 5 >/dev/null 2>&1 & echo $! > '{}'; {}",
            child_pid.display(),
            until_exists(&go)
        )
    } else {
        until_exists(&go)
    };
    let body = candidate_script(&pids, hold_from, &hold);
    if land {
        fs::write(
            dir.path().join("candidate.sh"),
            format!("#!/bin/sh\n{body}"),
        )
        .unwrap();
    } else {
        settled_script(&dir.path().join("candidate/brit"), &body);
    }
    let config = json!({
        "dir": dir.path(),
        "land": land,
        "budget_ms": u64::try_from(ROW159_BUDGET.as_millis()).unwrap(),
        "ceiling_ms": 60_000,
    });
    let runner = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            ROW159_RUNNER_TEST,
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("ROW159_RUNNER", config.to_string())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let runner_pid = runner.id() as i32;
    let mut thaw = Thaw {
        runner: Some(runner),
        candidate: None,
        child: None,
        go: go.clone(),
    };
    let candidate = loop {
        if let Some(&pid) = started_pids(&pids).get(hold_from - 1) {
            break pid;
        }
        let runner = thaw.runner.as_mut().unwrap();
        if runner.try_wait().unwrap().is_some() {
            let output = thaw.runner.take().unwrap().wait_with_output().unwrap();
            panic!(
                "the runner ended before run {hold_from}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    thaw.candidate = Some(candidate);
    let child = child.then(|| {
        let pid = (0..2000)
            .find_map(|_| {
                let pid = fs::read_to_string(&child_pid)
                    .ok()
                    .and_then(|text| text.trim().parse::<i32>().ok());
                if pid.is_none() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                pid
            })
            .expect("the candidate never started its child");
        thaw.child = Some(pid);
        pid
    });
    // Wait for the runner's clock to tick for this run: a freeze between its spawn and its
    // clock's start is never seen (no time is charged for it at all) and tests nothing here.
    let tick = dir.path().join("tick");
    let ticked = (0..2000).any(|_| {
        let ticked = fs::read_to_string(&tick).is_ok_and(|pid| pid == candidate.to_string());
        if !ticked {
            std::thread::sleep(Duration::from_millis(5));
        }
        ticked
    });
    assert!(
        ticked,
        "the runner's clock never ticked for run {hold_from}"
    );
    // io-guard's order: the runner (the root of this tree), then the candidate.
    signal(runner_pid, libc::SIGSTOP);
    wait_for_state(runner_pid, 'T');
    signal(candidate, libc::SIGSTOP);
    wait_for_state(candidate, 'T');
    if let Some(child) = child {
        signal(child, libc::SIGSTOP);
        wait_for_state(child, 'T');
    }
    std::thread::sleep(ROW159_HOLD);
    if let Some(child) = child {
        signal(child, libc::SIGCONT);
    }
    match resume {
        Resume::CandidateExitsFirst => {
            fs::write(&go, "").unwrap();
            signal(candidate, libc::SIGCONT);
            // It exits and stays a zombie: its parent, the runner, is still stopped.
            wait_for_state(candidate, 'Z');
            signal(runner_pid, libc::SIGCONT);
        }
        Resume::Together => {
            signal(candidate, libc::SIGCONT);
            signal(runner_pid, libc::SIGCONT);
            std::thread::sleep(Duration::from_millis(200));
            fs::write(&go, "").unwrap();
        }
    }
    thaw.candidate = None;
    let output = thaw.runner.take().unwrap().wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report = stdout
        .lines()
        .find_map(|line| line.split_once("ROW159 ").map(|(_, report)| report))
        .unwrap_or_else(|| {
            panic!(
                "no report from the runner: {stdout}{}",
                String::from_utf8_lossy(&output.stderr)
            )
        });
    let mut report: Value = serde_json::from_str(report).unwrap();
    if let Some(child) = child {
        report["child_alive_after"] = json!(proc_state(child).is_some_and(|state| state != 'Z'));
    }
    report
}

/// The charge a freeze test's runner reported, checked to have left the freeze uncharged:
/// what it charged is under the budget, and what it did not charge is more than the budget.
fn assert_freeze_uncharged(report: &Value, gap_ended_with: &str) {
    let budget = u64::try_from(ROW159_BUDGET.as_millis()).unwrap();
    assert!(report["charged_ms"].as_u64().unwrap() < budget, "{report}");
    assert!(
        report["uncharged_ms"].as_u64().unwrap() > budget,
        "{report}"
    );
    assert!(
        report["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|seen| seen == gap_ended_with),
        "{report}"
    );
}

#[test]
fn identity_leaves_a_freeze_of_its_runner_uncharged_when_the_candidate_exits_first() {
    // elohim-58's race: io-guard continues the candidate before the runner, the candidate
    // exits, and the runner's first tick finds its exit with no stop or continue to collect.
    let report = freeze_runner_with_candidate(false, 1, Resume::CandidateExitsFirst);

    assert_eq!(report["refusal"], Value::Null, "{report}");
    assert_eq!(report["version"], "brit fixture", "{report}");
    assert_freeze_uncharged(&report, "Some(Exited)");
}

#[test]
fn identity_leaves_a_freeze_of_its_runner_uncharged_when_it_collects_the_continue() {
    let report = freeze_runner_with_candidate(false, 1, Resume::Together);

    assert_eq!(report["refusal"], Value::Null, "{report}");
    assert_eq!(report["version"], "brit fixture", "{report}");
    assert_freeze_uncharged(&report, "Some(Continued)");
}

#[test]
fn identity_charges_a_freeze_of_its_runner_with_a_live_child_only_what_the_group_ran() {
    // As `brit --version` with its `epr feedback capture` child: the freeze lands while the
    // candidate and a child in its group both live, and the child outlives the gap's end. The
    // gap is charged the candidate's run plus the child's lifetime usage, not the whole gap.
    let report =
        freeze_runner_with_candidate_and_child(false, 1, Resume::CandidateExitsFirst, true);

    assert_eq!(report["refusal"], Value::Null, "{report}");
    assert_eq!(report["version"], "brit fixture", "{report}");
    assert_eq!(report["child_alive_after"], true, "{report}");
    assert_freeze_uncharged(&report, "Some(Exited)");
    let gaps = report["gaps"].as_array().unwrap();
    let exited = gaps.iter().position(|seen| seen == "Some(Exited)").unwrap();
    assert!(
        report["gap_others_ns"][exited]
            .as_u64()
            .is_some_and(|ns| ns > 0),
        "the child's usage was summed: {report}"
    );
}

#[test]
fn land_health_passes_a_candidate_frozen_with_its_runner_past_the_budget() {
    // Landing's health check runs the same identity: the candidate's second run (the first is
    // ingest's) is frozen with the runner past the budget and exits before the runner resumes.
    let report = freeze_runner_with_candidate(true, 2, Resume::CandidateExitsFirst);

    assert_eq!(report["refusal"], Value::Null, "{report}");
    assert_eq!(report["version"], "brit fixture", "{report}");
    assert_freeze_uncharged(&report, "Some(Exited)");
}

#[test]
fn land_health_refuses_a_slow_candidate_with_the_command_timeout_detail() {
    let f = Fixture::new("brit");
    let store = real_version_store(&f, ROW159_BUDGET, Duration::from_secs(30));
    let pids = f.path("slow.pids");
    let release = release_running(
        &f,
        &store,
        &format!("#!/bin/sh\n{}", candidate_script(&pids, 2, "sleep 30")),
    );

    let refusal = store
        .land(&release.cid, &f.commit(), f.tmp.path(), Transition::Forward)
        .unwrap_err();

    assert_eq!(refusal.kind, "health-identity-mismatch");
    assert!(
        refusal.detail.contains("exceeded 1000 ms of running"),
        "{}",
        refusal.detail
    );
    assert_eq!(started_pids(&pids).len(), 2, "ingest's run, then health's");
    assert!(store.head("current").is_none());
}

/// Row 159 follow-up: the test this binary re-executes as a runner process, so a candidate
/// can inherit EPR_BIN_RECORD, EPR_FEEDBACK_ROOT, a PATH and a cwd under a feedback-policy
/// tree without any of them being set in the process running the tests.
const PROBE_RUNNER_TEST: &str = "bin_store::tests::identity_probe_runner_process";

/// Row 159 follow-up: the runner process. It does nothing unless IDENTITY_PROBE_RUNNER names
/// a directory holding `candidate.sh`; then it ingests a brit release running that script and
/// lands it, so the candidate's `--version` runs once from ingest (the stage directory) and
/// once from landing's health check (the artifact directory). It prints the outcome after
/// `IDENTITY_PROBE ` (the harness may print the test's name before it on the same line).
#[test]
fn identity_probe_runner_process() {
    let Ok(dir) = std::env::var("IDENTITY_PROBE_RUNNER") else {
        return;
    };
    let f = Fixture::new("brit");
    let store = real_version_store(&f, Duration::from_secs(15), Duration::from_secs(300));
    let script = fs::read_to_string(Path::new(&dir).join("candidate.sh")).unwrap();
    let release = release_running(&f, &store, &script);
    let landed = store.land(&release.cid, &f.commit(), f.tmp.path(), Transition::Forward);
    let report = json!({
        "store": fs::canonicalize(&store.root).unwrap(),
        "artifact": fs::canonicalize(store.artifact(&release.cid).unwrap()).unwrap(),
        "refusal": landed.as_ref().err().map(|r| json!({"kind": r.kind, "detail": r.detail})),
    });
    println!("IDENTITY_PROBE {report}");
}

#[test]
fn identity_runs_a_candidate_from_its_own_directory_told_no_release_address_and_no_feedback_root() {
    // Modelled on tests/launcher.rs `a_candidate_named_by_an_override_is_told_no_release_address`,
    // with identity as the caller (lifecycle spec section 12). The candidate behaves as brit at
    // bb87dd952 does on --version: under a feedback-policy tree, found by cwd ancestry or named
    // by EPR_FEEDBACK_ROOT, it runs `epr feedback capture`, here a recorder first on its PATH.
    let dir = tempfile::tempdir().unwrap();
    let policy = dir.path().join("policy");
    fs::create_dir_all(policy.join(".epr-meta")).unwrap();
    fs::write(policy.join(".epr-meta/feedback-policy.json"), "{}\n").unwrap();
    let captures = dir.path().join("captures");
    settled_script(
        &dir.path().join("fakebin/epr"),
        &format!("echo \"$*\" >> '{}'\n", captures.display()),
    );
    let runs = dir.path().join("runs");
    fs::write(
        dir.path().join("candidate.sh"),
        format!(
            "#!/bin/sh\n\
             printf '%s|%s|%s|%s|%s|%s|%s\\n' \"$(pwd -P)\" \"$0\" \
             \"${{EPR_FEEDBACK_ROOT+feedback-root}}\" \"${{EPR_BIN_RECORD+bin-record}}\" \
             \"${{EPR_FEEDBACK_EMITTER+feedback-emitter}}\" \"${{EPR_FEEDBACK_CLAIM+feedback-claim}}\" \
             \"${{EPR_FEEDBACK_INVOCATION+feedback-invocation}}\" >> '{runs}'\n\
             d=$(pwd -P)\n\
             while [ -n \"$d\" ]; do\n\
             if [ -f \"$d/.epr-meta/feedback-policy.json\" ] || [ -n \"${{EPR_FEEDBACK_ROOT+x}}\" ]; then\n\
             epr feedback capture --emitter \"${{EPR_BIN_RECORD-unrecorded}}\"; break\n\
             fi\n\
             d=${{d%/*}}\n\
             done\n\
             echo brit fixture\n\
             echo 'source HEAD: {head}'\n",
            runs = runs.display(),
            head = "a".repeat(40),
        ),
    )
    .unwrap();
    let path = format!(
        "{}:{}",
        dir.path().join("fakebin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            PROBE_RUNNER_TEST,
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .current_dir(&policy)
        .env("IDENTITY_PROBE_RUNNER", dir.path())
        .env("EPR_FEEDBACK_ROOT", &policy)
        .env("EPR_BIN_RECORD", "release:someone-else")
        .env("EPR_FEEDBACK_EMITTER", "release:someone-else")
        .env("EPR_FEEDBACK_CLAIM", "someone/else")
        .env("EPR_FEEDBACK_INVOCATION", "someone-elses-invocation")
        .env("PATH", path)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = stdout
        .lines()
        .find_map(|line| line.split_once("IDENTITY_PROBE ").map(|(_, r)| r))
        .map(|r| serde_json::from_str(r).unwrap())
        .unwrap_or_else(|| panic!("no report: {stdout}"));
    assert_eq!(report["refusal"], Value::Null, "{report}");

    let runs = fs::read_to_string(&runs).unwrap();
    let runs: Vec<Vec<&str>> = runs.lines().map(|l| l.split('|').collect()).collect();
    assert_eq!(runs.len(), 2, "ingest's run, then health's: {runs:?}");
    for run in &runs {
        assert_eq!(run[2], "", "a candidate is told no feedback root: {run:?}");
        assert_eq!(
            run[3], "",
            "a candidate is told no release address: {run:?}"
        );
        assert_eq!(
            run[4], "",
            "a candidate is told no feedback emitter: {run:?}"
        );
        assert_eq!(run[5], "", "a candidate is told no feedback claim: {run:?}");
        assert_eq!(
            run[6], "",
            "a candidate is told no feedback invocation: {run:?}"
        );
    }
    // Ingest runs the candidate from its private stage directory, the directory it was
    // staged in; health runs it from its artifact directory.
    let stage = Path::new(runs[0][0]);
    assert_eq!(
        stage.parent().unwrap(),
        Path::new(report["store"].as_str().unwrap()),
        "{runs:?}"
    );
    assert!(
        stage
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(".staging."),
        "{runs:?}"
    );
    assert_eq!(
        Path::new(runs[0][1]).parent().unwrap().file_name(),
        stage.file_name(),
        "{runs:?}"
    );
    assert_eq!(runs[1][0], report["artifact"].as_str().unwrap(), "{runs:?}");
    assert!(
        !captures.exists(),
        "a probe leaves no feedback capture: {}",
        fs::read_to_string(&captures).unwrap_or_default()
    );
}

#[test]
fn identity_charges_a_candidate_stopped_by_another_process_while_its_runner_ticks() {
    // The runner keeps ticking, so the stop is not its own freeze: the candidate's or a
    // third party's doing, charged as running, and refused at the budget.
    let f = Fixture::new("brit");
    let store = identity_store(
        &f.path("identity-store"),
        ROW159_BUDGET,
        Duration::from_secs(30),
    );
    let pids = f.path("held.pids");
    settled_script(
        &f.path("held/brit"),
        &candidate_script(&pids, 1, "sleep 0.3"),
    );
    let stopper = stop_first_run(pids.clone(), Some(Duration::from_millis(2000)));

    let refusal = store
        .identity(&f.path("held"), "unused", "fixture")
        .unwrap_err();

    assert!(stopper.join().unwrap(), "the candidate never started");
    assert_eq!(refusal.kind, "command-timeout");
    assert!(
        refusal.detail.contains("exceeded 1000 ms of running"),
        "{}",
        refusal.detail
    );
    assert!(not_charged_ms(&refusal.detail) < 100, "{}", refusal.detail);
    assert_eq!(started_pids(&pids).len(), 1, "one run, never repeated");
}

#[test]
fn identity_refuses_a_slow_candidate_at_its_running_budget() {
    let f = Fixture::new("brit");
    let store = identity_store(
        &f.path("identity-store"),
        Duration::from_millis(500),
        Duration::from_secs(30),
    );
    let pids = f.path("slow.pids");
    settled_script(
        &f.path("slow/brit"),
        &format!("echo $$ >> '{}'\nsleep 30\n", pids.display()),
    );

    let refusal = store
        .identity(&f.path("slow"), "unused", "fixture")
        .unwrap_err();

    assert_eq!(refusal.kind, "command-timeout");
    assert!(
        refusal.detail.contains("exceeded 500 ms of running"),
        "{}",
        refusal.detail
    );
    assert_eq!(started_pids(&pids).len(), 1);
}

#[test]
fn identity_charges_a_candidate_that_keeps_stopping_itself() {
    // A hostile candidate stops itself again and again and a forked helper continues it at
    // once. The runner keeps ticking, so every stop is charged as running: the budget ends it
    // with nothing left uncharged.
    let f = Fixture::new("brit");
    let store = identity_store(
        &f.path("identity-store"),
        ROW159_BUDGET,
        Duration::from_secs(30),
    );
    let pids = f.path("hostile.pids");
    settled_script(
        &f.path("hostile/brit"),
        &format!(
            "echo $$ >> '{}'\n\
             ( while kill -CONT $$ 2>/dev/null; do :; done ) &\n\
             while :; do i=0; while [ $i -lt 100 ]; do i=$((i+1)); done; kill -STOP $$; done\n",
            pids.display()
        ),
    );

    let refusal = store
        .identity(&f.path("hostile"), "unused", "fixture")
        .unwrap_err();

    assert_eq!(refusal.kind, "command-timeout");
    assert!(
        refusal.detail.contains("exceeded 1000 ms of running"),
        "{}",
        refusal.detail
    );
    assert!(not_charged_ms(&refusal.detail) < 100, "{}", refusal.detail);
}

#[test]
fn identity_charges_a_helper_that_runs_while_the_candidate_is_stopped() {
    // The candidate forks a busy-looping helper into its own process group and stops itself;
    // nothing continues it. Its stopped time is charged, so the budget ends it long before
    // the ceiling.
    let f = Fixture::new("brit");
    let store = identity_store(
        &f.path("identity-store"),
        ROW159_BUDGET,
        Duration::from_secs(30),
    );
    let pids = f.path("helper.pids");
    settled_script(
        &f.path("helper/brit"),
        &format!(
            "echo $$ >> '{}'\n( while :; do :; done ) &\nkill -STOP $$\necho brit fixture\n",
            pids.display()
        ),
    );

    let refusal = store
        .identity(&f.path("helper"), "unused", "fixture")
        .unwrap_err();

    assert_eq!(refusal.kind, "command-timeout");
    assert!(
        refusal.detail.contains("exceeded 1000 ms of running"),
        "{}",
        refusal.detail
    );
}

#[test]
fn identity_checks_its_wall_ceiling_at_every_tick() {
    // With a running budget above the ceiling, a slow candidate is refused at the ceiling.
    let f = Fixture::new("brit");
    let store = identity_store(
        &f.path("identity-store"),
        Duration::from_secs(10),
        Duration::from_millis(1500),
    );
    let pids = f.path("ceiling.pids");
    settled_script(
        &f.path("ceiling/brit"),
        &format!("echo $$ >> '{}'\nsleep 30\n", pids.display()),
    );

    let refusal = store
        .identity(&f.path("ceiling"), "unused", "fixture")
        .unwrap_err();

    assert_eq!(refusal.kind, "command-timeout");
    assert!(
        refusal.detail.contains("reached the 1500 ms wall ceiling"),
        "{}",
        refusal.detail
    );
    assert_eq!(started_pids(&pids).len(), 1);
}

#[test]
fn running_charge_leaves_uncharged_only_a_runner_gap_that_ends_with_evidence() {
    // Synthetic ticks for each case of the rule.
    use super::source::Seen;
    let ms = Duration::from_millis;
    let mut charge = super::source::RunningCharge::default();
    // `others` is what the rest of the candidate's group ran (zero: alone in it).
    let alone = Some(Duration::ZERO);
    // The runner kept ticking: charged in full, whatever the candidate's state, a collected
    // stop and the intervals after it included.
    charge.tick(ms(5), None, Some(ms(1)), alone);
    charge.tick(ms(5), Some(Seen::Stopped), Some(ms(0)), alone);
    charge.tick(ms(5), None, Some(ms(0)), alone);
    charge.tick(ms(5), Some(Seen::Continued), Some(ms(0)), None);
    assert_eq!((charge.charged, charge.uncharged), (ms(20), ms(0)));
    // A gap (the runner frozen) ending with a collected stop or continue: what the candidate
    // ran over the gap.
    charge.tick(ms(40_000), Some(Seen::Continued), Some(ms(200)), alone);
    assert_eq!((charge.charged, charge.uncharged), (ms(220), ms(39_800)));
    charge.tick(ms(1_000), Some(Seen::Stopped), Some(ms(10)), alone);
    assert_eq!((charge.charged, charge.uncharged), (ms(230), ms(40_790)));
    // A gap ending with the candidate's exit and nothing else (elohim-58's case): what it ran.
    charge.tick(ms(30_000), Some(Seen::Exited), Some(ms(3)), alone);
    assert_eq!((charge.charged, charge.uncharged), (ms(233), ms(70_787)));
    // A gap with no evidence: the runner alone may have been stopped, the whole gap charged.
    charge.tick(ms(20_000), None, Some(ms(1)), alone);
    assert_eq!(charge.charged, ms(20_233));
    // Others in the group, every one readable: what the candidate ran plus their lifetimes.
    charge.tick(ms(10_000), Some(Seen::Exited), Some(ms(1)), Some(ms(40)));
    assert_eq!((charge.charged, charge.uncharged), (ms(20_274), ms(80_746)));
    // Others in the group, one unreadable: the whole gap.
    charge.tick(ms(10_000), Some(Seen::Exited), Some(ms(1)), None);
    assert_eq!(charge.charged, ms(30_274));
    // A gap ending with evidence and the candidate's usage unreadable: the whole gap.
    charge.tick(ms(5_000), Some(Seen::Continued), None, alone);
    assert_eq!(charge.charged, ms(35_274));
    // What it and its group ran is never charged beyond the gap.
    charge.tick(ms(200), Some(Seen::Stopped), Some(ms(100)), Some(ms(5_000)));
    assert_eq!((charge.charged, charge.uncharged), (ms(35_474), ms(80_746)));
    assert_eq!(
        charge.gaps,
        vec![
            (Some(Seen::Continued), alone),
            (Some(Seen::Stopped), alone),
            (Some(Seen::Exited), alone),
            (None, alone),
            (Some(Seen::Exited), Some(ms(40))),
            (Some(Seen::Exited), None),
            (Some(Seen::Continued), alone),
            (Some(Seen::Stopped), Some(ms(5_000))),
        ]
    );
    // A thread born between two readings counts from zero; one that exited adds nothing;
    // reaped children's CPU is added.
    let before = super::source::Usage {
        threads: BTreeMap::from([(1, 1_000), (2, 5_000)]),
        cpu_ns: 0,
        reaped_ns: 10_000,
    };
    let after = super::source::Usage {
        threads: BTreeMap::from([(1, 4_000), (3, 2_000)]),
        cpu_ns: 1_000,
        reaped_ns: 13_000,
    };
    assert_eq!(after.ran_since(&before), Duration::from_nanos(8_000));
    // The command's own CPU stands in when larger: an exited thread's time is kept there.
    let after = super::source::Usage {
        threads: BTreeMap::from([(1, 2_000)]),
        cpu_ns: 20_000,
        reaped_ns: 10_000,
    };
    assert_eq!(after.ran_since(&before), Duration::from_nanos(20_000));
}

#[test]
fn proc_stat_fields_are_read_after_the_last_parenthesis() {
    // Field 2 is the command name, which may hold spaces and ") ".
    let line = "4242 (evil) S 1 2 (x) R 1 4242 4242 0 -1 0 0 0 0 0 7 8 30 12 20 0 1 0 100 0 0\n";
    assert_eq!(
        super::source::parse_stat(line),
        Some(super::source::ProcStat {
            pgrp: 4242,
            cpu_ticks: 15,
            reaped_ticks: 42,
        })
    );
    assert_eq!(super::source::parse_stat("4242 (no close paren R 1"), None);
    let own = fs::read_to_string("/proc/self/stat").unwrap();
    // SAFETY: getpgrp has no preconditions.
    let group = unsafe { libc::getpgrp() } as u32;
    assert!(super::source::parse_stat(&own).is_some_and(|stat| stat.pgrp == group));
}

#[test]
fn identity_observes_a_quick_candidate_exit_in_a_runner_started_with_sigchld_ignored() {
    // Row 159 LOW-1: a runner whose parent handed it SIGCHLD ignored. The kernel would reap the
    // candidate at its exit and the runner would never find it; the runner holds SIGCHLD at its
    // default while the run is in flight, then puts back the ignored SIGCHLD it found.
    let dir = tempfile::tempdir().unwrap();
    settled_script(
        &dir.path().join("candidate/brit"),
        &candidate_script(&dir.path().join("pids"), 99, ":"),
    );
    let config = json!({
        "dir": dir.path(),
        "land": false,
        "ignore_sigchld": true,
        "budget_ms": u64::try_from(ROW159_BUDGET.as_millis()).unwrap(),
        "ceiling_ms": 60_000,
    });
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            ROW159_RUNNER_TEST,
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("ROW159_RUNNER", config.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = stdout
        .lines()
        .find_map(|line| line.split_once("ROW159 ").map(|(_, report)| report))
        .map(|report| serde_json::from_str(report).unwrap())
        .unwrap_or_else(|| panic!("no report: {stdout}"));
    assert_eq!(report["refusal"], Value::Null, "{report}");
    assert_eq!(report["version"], "brit fixture", "{report}");
    assert_eq!(
        report["sigchld_ignored_after"], true,
        "the ignored SIGCHLD the runner found is restored: {report}"
    );
}

#[test]
fn identity_refuses_a_candidate_reaped_outside_its_runner_and_signals_no_group() {
    // Row 159 LOW-1: once waitid answers ECHILD the candidate is no longer the runner's child,
    // and its pid, its group's id, may name another process's group. The runner refuses at
    // once and kills nothing; it does not tick on to the budget and kill that id.
    let f = Fixture::new("brit");
    let store = identity_store(
        &f.path("identity-store"),
        ROW159_BUDGET,
        Duration::from_secs(30),
    );
    settled_script(
        &f.path("reaped/brit"),
        &candidate_script(&f.path("reaped.pids"), 99, ":"),
    );
    super::source::GROUP_KILLS.with(|kills| kills.borrow_mut().clear());
    super::source::REAP_UNDER_RUNNER.with(|reap| reap.set(true));

    let refusal = store
        .identity(&f.path("reaped"), "unused", "fixture")
        .unwrap_err();

    assert!(
        !super::source::REAP_UNDER_RUNNER.with(std::cell::Cell::get),
        "the seam reaped the candidate"
    );
    assert_eq!(
        super::source::GROUP_KILLS.with(|kills| kills.borrow().clone()),
        Vec::<u32>::new(),
        "no group is signalled after ECHILD: {}",
        refusal.detail
    );
    assert_eq!(refusal.kind, "command-timeout");
    assert!(
        refusal.detail.contains("its exit could not be observed")
            && refusal.detail.contains("was sent no signal"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_child_stopped_and_continued_unobserved_is_collected_once() {
    // The runner stopped with its child and continued with it: the child's stop was never
    // collected, and its continued state is what the runner reads on resume.
    let mut child = std::process::Command::new("/bin/sh")
        .args(["-c", "sleep 5"])
        .spawn()
        .unwrap();
    let pid = child.id();
    // SAFETY: signals to this test's own child.
    unsafe { libc::kill(pid as i32, libc::SIGSTOP) };
    wait_for_state(pid as i32, 'T');
    // SAFETY: as above.
    unsafe { libc::kill(pid as i32, libc::SIGCONT) };

    let first = super::source::child_event(pid);
    let second = super::source::child_event(pid);
    let _ = child.kill();
    let _ = child.wait();

    assert_eq!(
        first,
        Some(super::source::Seen::Continued),
        "the pending continue is collected"
    );
    assert_eq!(second, None, "and collected once");
}

#[test]
fn a_childs_exit_is_found_without_reaping_it_and_its_usage_read_from_the_zombie() {
    let mut child = std::process::Command::new("/bin/sh")
        .args(["-c", "i=0; while [ $i -lt 20000 ]; do i=$((i+1)); done"])
        .spawn()
        .unwrap();
    let pid = child.id();
    let before = super::source::Usage::read(pid);
    let exited = (0..2000).any(|_| {
        let exited = super::source::child_exited(pid) == Ok(true);
        if !exited {
            std::thread::sleep(Duration::from_millis(5));
        }
        exited
    });
    assert!(exited, "the child never exited");
    assert_eq!(proc_state(pid as i32), Some('Z'), "found, not reaped");
    let zombie = super::source::Usage::read(pid).expect("a zombie's usage is readable");
    assert!(zombie.threads.contains_key(&pid), "{zombie:?}");
    assert!(before.is_some_and(|before| zombie.ran_since(&before) > Duration::ZERO));
    assert!(
        child.try_wait().unwrap().is_some(),
        "still reaped by try_wait"
    );
}

#[test]
fn f2_machine_output_contracts_validate_real_outputs_and_reject_missing_fields() {
    let f = Fixture::new("epr");
    let r = f.release("a");
    let bootstrap = f.store.bootstrap(f.tmp.path(), None).unwrap();
    let pin = f
        .store
        .pin(&identity("contract"), None, false, None)
        .unwrap();
    let outputs = json!([
        ["bin-resolution", f.store.resolve_current(None).unwrap()],
        ["source-state", f.store.source_state(f.tmp.path()).unwrap()],
        [
            "bin-status",
            f.store
                .status(&identity("contract"), None, false, &|_| None)
                .unwrap()
        ],
        ["bin-pin", pin],
        ["bin-release", r],
        ["bin-bootstrap", bootstrap],
        ["bin-gc", f.store.gc(Path::new("/absent"), None).unwrap()],
        ["bin-migrate", f.store.migrate().unwrap()],
        ["bin-install-launcher", f.install().unwrap()],
        ["bin-follow", f.store.follow(f.tmp.path(), None).unwrap()],
        ["bin-shadows", f.store.shadows("")]
    ]);
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/schemas/v1/views");
    for row in outputs.as_array().unwrap() {
        let name = row[0].as_str().unwrap();
        let value = &row[1];
        let schema: Value = read_json(&base.join(format!("{name}.schema.json"))).unwrap();
        let mut options = jsonschema::options();
        for referenced in ["bin-release", "bin-shadows"] {
            let resource: Value =
                read_json(&base.join(format!("{referenced}.schema.json"))).unwrap();
            options.with_resource(
                format!("epr:schema:view:{referenced}"),
                jsonschema::Resource::from_contents(resource).unwrap(),
            );
        }
        let validator = options.build(&schema).unwrap();
        validator
            .validate(value)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            !validator.is_valid(&json!({})),
            "{name} accepts missing fields"
        );
        if let Some(required) = schema["required"].as_array() {
            for key in required {
                let mut bad = value.clone();
                bad.as_object_mut().unwrap().remove(key.as_str().unwrap());
                assert!(!validator.is_valid(&bad), "{name} accepts missing {key}");
            }
        }
        if schema["additionalProperties"] == false {
            let mut bad = value.clone();
            bad["unexpected"] = json!(true);
            assert!(
                !validator.is_valid(&bad),
                "{name} accepts unexpected fields"
            );
        }
        if name == "bin-follow" {
            // F1: `attempt` is optional, so an older epr's answer still validates; a refusal
            // names its kind; and nothing beyond the outcome and kind is part of it.
            let refused = json!({"followed": false, "why": "dirty",
                "attempt": {"outcome": "refused", "kind": "checkout-dirty"}});
            assert!(validator.is_valid(&refused), "{name}: a refusal's attempt");
            assert!(validator.is_valid(&json!({"followed": false, "why": "dirty"})));
            // An unchanged head says why it is the checkout's and which head it is.
            let unchanged = json!({"followed": false, "why": "x", "attempt":
                {"outcome": "unchanged", "kind": "no-source-change", "head": "bafy"}});
            assert!(
                validator.is_valid(&unchanged),
                "{name}: an unchanged attempt"
            );
            for bad in [
                json!({"followed": false, "why": "x", "attempt": {"outcome": "refused"}}),
                json!({"followed": false, "why": "x", "attempt": {"outcome": "pending"}}),
                json!({"followed": false, "why": "x",
                    "attempt": {"outcome": "unchanged", "id": "1-2-3"}}),
                json!({"followed": false, "why": "x",
                    "attempt": {"outcome": "unchanged", "head": "bafy"}}),
                json!({"followed": false, "why": "x", "attempt":
                    {"outcome": "unchanged", "kind": "unclassified", "head": "bafy"}}),
                json!({"followed": false, "why": "x",
                    "attempt": {"outcome": "landed", "kind": "x", "head": "bafy"}}),
                json!({"followed": false, "why": "x", "attempt": {"outcome": "landed"}}),
            ] {
                assert!(!validator.is_valid(&bad), "{name} accepts {bad}");
            }
        }
    }
}

#[test]
fn f2_ingest_deadline_releases_mutation_lock_after_fork() {
    let f = Fixture::new("brit");
    let registry: Registry =
        serde_json::from_value(json!({"version":1,"tools":{"brit":{"bins":["brit"]}}})).unwrap();
    let store = Store::new(f.path("timeout-store"), "brit", &registry).unwrap();
    let bad = f.path("forker");
    atomic_bytes(&bad, b"#!/bin/sh\nsleep 60 &\nexit 0\n", 0o755).unwrap();
    let options = IngestOptions {
        source_commit: Some("fixture".into()),
        tree_clean: Some(false),
        ..Default::default()
    };
    let error = store.ingest(&bad, &options).unwrap_err();
    assert_eq!(error.kind, "command-timeout");
    // Refused at the running budget, not the wall ceiling: the lock is held 15 s, not 300.
    assert!(
        error.detail.contains("exceeded 15000 ms of running"),
        "{}",
        error.detail
    );
    atomic_bytes(&bad, b"#!/bin/sh\necho brit fixture\n", 0o755).unwrap();
    assert!(
        store.ingest(&bad, &options).is_ok(),
        "timeout must release mutation lock"
    );
}

#[test]
fn f2_landing_link_failure_is_repaired_by_bootstrap() {
    let f = Fixture::new("epr");
    let old = f.release("old");
    f.land(&old).unwrap();
    let new = f.release("new");
    // Force the link rename to fail after the JSON commit, the same durable cut as a crash.
    fs::remove_file(f.store.root.join("current")).unwrap();
    fs::create_dir(f.store.root.join("current")).unwrap();
    assert_eq!(f.land(&new).unwrap_err().kind, "io");
    assert_eq!(f.store.head("current"), Some(new.cid.clone()));
    assert_eq!(f.store.head("previous"), Some(old.cid));
    fs::remove_dir(f.store.root.join("current")).unwrap();
    assert_eq!(f.store.bootstrap(f.tmp.path(), None).unwrap().cid, new.cid);
    assert_eq!(read_link(&f.store.root.join("current")), Some(new.cid));
}

#[test]
fn f2_cache_prefers_nearest_ancestor_and_skips_failed_health() {
    for fails in [false, true] {
        let f = Fixture::new("epr");
        let oldest = f.release("oldest");
        f.state.lock().unwrap().head = "b".repeat(40);
        let nearest = f.release("nearest");
        let head = "c".repeat(40);
        {
            let mut state = f.state.lock().unwrap();
            state.head = head.clone();
            state
                .distances
                .insert(format!("{}..{head}", oldest.provenance.source_commit), 3);
            state
                .distances
                .insert(format!("{}..{head}", nearest.provenance.source_commit), 1);
        }
        if fails {
            f.state.lock().unwrap().health_bad = Some(nearest.cid.clone());
        }
        assert_eq!(
            f.store.bootstrap(f.tmp.path(), None).unwrap().cid,
            if fails { oldest.cid } else { nearest.cid }
        );
    }
}

#[test]
fn f2_bootstrap_recovers_a_legacy_first_landing_without_metadata() {
    let f = Fixture::new("epr");
    let release = f.release("first");
    // The old publisher could crash after its first symlink write, before any JSON existed.
    atomic_link(&f.store.root.join("current"), Path::new(&release.cid)).unwrap();
    assert!(f.store.head_repair_needed());
    f.store.bootstrap(f.tmp.path(), None).unwrap();
    assert!(!f.store.head_repair_needed());
    let committed: Value = read_json(&f.store.root.join("current.json")).unwrap();
    assert_eq!(committed["cid"], release.cid);
    assert_eq!(committed["commit"], f.commit());
    f.land(&release).unwrap();
}

fn release_opening(f: &Fixture, label: &str, statement: &str) -> Release {
    f.release(label);
    f.store
        .ingest(
            &f.path(label),
            &IngestOptions {
                source_commit: Some(f.commit()),
                tree_clean: Some(true),
                gate_run: Some("payload-format-statement-test".into()),
                payload_formats: Some(statement.into()),
                ..Default::default()
            },
        )
        .unwrap()
}

#[test]
fn land_refuses_a_held_incompatible_payload_format_and_keeps_the_installed_head() {
    let mut f = Fixture::new("epr");
    let old = f.release("installed-directory-release");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = release_opening(&f, "held-directory-candidate", "directory-v1");
    f.store = f
        .store
        .clone()
        .with_payload_store_format(Some("blob-store-v1"));

    let refusal = f.land(&candidate).unwrap_err();

    assert_eq!(refusal.kind, "payload-format-incompatible");
    assert_eq!(
        refusal.detail,
        "refused: release opens directory-v1; this device's payload store is blob-store-v1"
    );
    assert_eq!(f.store.head("current"), Some(old.cid));
}

#[test]
fn failed_payload_format_probe_is_recorded_and_refuses_land_with_its_reason() {
    let mut f = Fixture::new("epr");
    let path = f.path("probe-failed-candidate");
    fs::write(&path, "probe-failed-candidate").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let candidate = f
        .store
        .ingest_with_payload_formats(
            &path,
            &IngestOptions {
                source_commit: Some(f.commit()),
                tree_clean: Some(true),
                gate_run: Some("payload-format-probe-failure-test".into()),
                ..Default::default()
            },
            |_| Err("Text file busy (os error 26)".into()),
        )
        .unwrap();
    assert_eq!(
        candidate.extra[PAYLOAD_FORMATS_PROBE_FIELD],
        "failed: Text file busy (os error 26)"
    );
    assert!(candidate.extra.get(PAYLOAD_FORMATS_FIELD).is_none());
    f.store = f
        .store
        .clone()
        .with_payload_store_format(Some("directory-v1"));

    let refusal = f.land(&candidate).unwrap_err();

    assert_eq!(refusal.kind, "payload-format-probe-failed");
    assert_eq!(
        refusal.detail,
        "payload formats are unknown: failed: Text file busy (os error 26); this device's payload store is directory-v1"
    );
    assert_eq!(f.store.head("current"), None);
}

#[test]
fn revert_admits_a_previously_landed_statementless_release_with_a_note() {
    let mut f = Fixture::new("epr");
    let old = f.release("previously-landed-unstated");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let current = release_opening(&f, "blob-current", "blob-store-v1");
    f.store = f
        .store
        .clone()
        .with_payload_store_format(Some("blob-store-v1"));
    f.land(&current).unwrap();
    f.state.lock().unwrap().head = old.provenance.source_commit.clone();

    let reverted = f
        .store
        .land(
            &old.cid,
            &old.provenance.source_commit,
            f.tmp.path(),
            Transition::Revert,
        )
        .unwrap();

    assert_eq!(f.store.head("current"), Some(old.cid));
    assert!(reverted.extra["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["kind"] == "payload-format-unstated-revert"
            && row["detail"]
                == "payload format is unstated; this release ran on this device before"));
}

#[test]
fn revert_refuses_a_previously_landed_statement_that_excludes_the_store_format() {
    let mut f = Fixture::new("epr");
    let old = release_opening(&f, "previously-landed-directory", "directory-v1");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let current = release_opening(&f, "blob-current", "blob-store-v1");
    f.store = f
        .store
        .clone()
        .with_payload_store_format(Some("blob-store-v1"));
    f.land(&current).unwrap();
    f.state.lock().unwrap().head = old.provenance.source_commit.clone();

    let refusal = f
        .store
        .land(
            &old.cid,
            &old.provenance.source_commit,
            f.tmp.path(),
            Transition::Revert,
        )
        .unwrap_err();

    assert_eq!(refusal.kind, "payload-format-incompatible");
    assert_eq!(f.store.head("current"), Some(current.cid));
}

#[test]
fn revert_refuses_a_statementless_release_never_landed_on_this_device() {
    let mut f = Fixture::new("epr");
    let never_landed = f.release("never-landed-unstated");
    f.state.lock().unwrap().head = "b".repeat(40);
    let current = release_opening(&f, "blob-current", "blob-store-v1");
    f.store = f
        .store
        .clone()
        .with_payload_store_format(Some("blob-store-v1"));
    f.land(&current).unwrap();
    f.state.lock().unwrap().head = never_landed.provenance.source_commit.clone();

    let refusal = f
        .store
        .land(
            &never_landed.cid,
            &never_landed.provenance.source_commit,
            f.tmp.path(),
            Transition::Revert,
        )
        .unwrap_err();

    assert_eq!(refusal.kind, "payload-format-incompatible");
    assert_eq!(f.store.head("current"), Some(current.cid));
}

#[test]
fn a_landing_that_failed_before_the_head_was_written_does_not_make_a_revert_eligible() {
    let mut f = Fixture::new("epr");
    let orphan = f.release("ring-set-head-never-written");
    // A landing sets the ring and saves the record before current.json is written; a failure in
    // between leaves exactly this record: ring `landed`, no head publication.
    let mut record = f.store.record(&orphan.cid).unwrap();
    record.ring = "landed".into();
    f.store.save(&record).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let current = release_opening(&f, "blob-current", "blob-store-v1");
    f.store = f
        .store
        .clone()
        .with_payload_store_format(Some("blob-store-v1"));
    f.land(&current).unwrap();
    f.state.lock().unwrap().head = orphan.provenance.source_commit.clone();

    let refusal = f
        .store
        .land(
            &orphan.cid,
            &orphan.provenance.source_commit,
            f.tmp.path(),
            Transition::Revert,
        )
        .unwrap_err();

    assert_eq!(refusal.kind, "payload-format-incompatible");
    assert_eq!(f.store.head("current"), Some(current.cid));
}

#[test]
fn declared_follow_and_arrival_keep_the_installed_head_for_a_held_incompatible_candidate() {
    use ark_core::declaration::{Follow, FollowMode};
    let mut f = Fixture::new("epr");
    let old = f.release("arrival-installed");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    release_opening(&f, "arrival-held-incompatible", "directory-v1");
    f.store = f
        .store
        .clone()
        .with_payload_store_format(Some("blob-store-v1"));
    let follow = Follow {
        channel: "bin:epr".into(),
        mode: FollowMode::Apply,
        pin: None,
    };

    let refusal = f
        .store
        .follow_declared(f.tmp.path(), None, &follow)
        .unwrap_err();

    assert_eq!(refusal.kind, "payload-format-incompatible");
    assert_eq!(f.store.head("current"), Some(old.cid));
}

#[test]
fn pinned_arrival_keeps_the_installed_head_for_a_held_incompatible_candidate() {
    use ark_core::declaration::{Follow, FollowMode};
    let mut f = Fixture::new("epr");
    let old = f.release("pinned-arrival-installed");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = release_opening(&f, "pinned-arrival-held-incompatible", "directory-v1");
    f.store = f
        .store
        .clone()
        .with_payload_store_format(Some("blob-store-v1"));

    let refusal = f
        .store
        .follow_declared(
            f.tmp.path(),
            None,
            &Follow {
                channel: "bin:epr".into(),
                mode: FollowMode::Apply,
                pin: Some(candidate.cid.clone()),
            },
        )
        .unwrap_err();

    assert_eq!(refusal.kind, "payload-format-incompatible");
    assert_eq!(f.store.head("current"), Some(old.cid));
}

#[test]
fn compatible_held_candidate_still_lands_through_declared_follow() {
    use ark_core::declaration::{Follow, FollowMode};
    let mut f = Fixture::new("epr");
    let old = f.release("compatible-installed");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = release_opening(&f, "compatible-held", "blob-store-v1,directory-v1");
    f.store = f
        .store
        .clone()
        .with_payload_store_format(Some("blob-store-v1"));

    f.store
        .follow_declared(
            f.tmp.path(),
            None,
            &Follow {
                channel: "bin:epr".into(),
                mode: FollowMode::Apply,
                pin: Some(candidate.cid.clone()),
            },
        )
        .unwrap();

    assert_eq!(f.store.head("current"), Some(candidate.cid));
}

fn apply_follow() -> ark_core::declaration::Follow {
    ark_core::declaration::Follow {
        channel: "bin:epr".into(),
        mode: ark_core::declaration::FollowMode::Apply,
        pin: None,
    }
}

fn follow_fixture_without_release() -> Fixture {
    let f = Fixture::new("epr");
    let old = f.release("follow-build-role-old");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    f
}

fn cargo_build_calls(f: &Fixture) -> usize {
    f.state
        .lock()
        .unwrap()
        .calls
        .iter()
        .filter(|call| {
            call.program == "cargo" && call.args.first().is_some_and(|arg| arg == "build")
        })
        .count()
}

#[test]
fn non_builder_with_no_release_refuses_and_never_calls_cargo() {
    let f = follow_fixture_without_release();
    let commit = f.commit();
    let refusal = f
        .store
        .follow_declared_for_build(
            f.tmp.path(),
            None,
            &apply_follow(),
            &FollowBuild::not_builder("carrier", "did:key:z6MkBuilder"),
        )
        .unwrap_err();

    assert_eq!(refusal.kind, "not-a-builder");
    assert!(refusal.detail.contains(&format!("no release for {commit}")));
    assert!(refusal.detail.contains("verified current unavailable"));
    assert!(refusal.detail.contains("no verified stored candidate"));
    assert!(refusal.detail.contains("no local closure supplied"));
    assert!(refusal
        .detail
        .contains("draw it from did:key:z6MkBuilder once it holds one"));
    assert!(refusal.detail.contains(
        "epr device build-role builder --until <RFC3339>; retry: epr bin follow --tool epr"
    ));
    assert_eq!(cargo_build_calls(&f), 0);
}

#[test]
fn non_builder_bootstrap_refuses_before_calling_cargo() {
    let f = Fixture::new("epr");
    let commit = f.commit();
    let refusal = f
        .store
        .bootstrap_for_build(
            f.tmp.path(),
            None,
            &FollowBuild::not_builder("neither", "a builder device"),
        )
        .unwrap_err();

    assert_eq!(refusal.kind, "not-a-builder");
    assert!(refusal.detail.contains(&format!("no release for {commit}")));
    assert!(refusal.detail.contains("build-role neither"));
    assert!(refusal.detail.contains("epr bin follow --tool epr"));
    assert_eq!(cargo_build_calls(&f), 0);
}

#[test]
fn builder_with_no_release_keeps_the_local_build_fallback() {
    let f = follow_fixture_without_release();
    let refusal = f
        .store
        .follow_declared_for_build(f.tmp.path(), None, &apply_follow(), &FollowBuild::builder())
        .unwrap_err();

    assert_eq!(refusal.kind, "bootstrap-unavailable");
    assert!(
        cargo_build_calls(&f) > 0,
        "the builder still reaches build_release"
    );
}

#[test]
fn non_builder_with_a_drawn_release_uses_it_without_calling_cargo() {
    let f = follow_fixture_without_release();
    // The CLI draw has already verified and ingested the sibling's release before lifecycle runs.
    let candidate = f.release("drawn-release");

    f.store
        .follow_declared_for_build(
            f.tmp.path(),
            None,
            &apply_follow(),
            &FollowBuild::not_builder("neither", "did:key:z6MkBuilder"),
        )
        .unwrap();

    assert_eq!(f.store.head("current"), Some(candidate.cid));
    assert_eq!(cargo_build_calls(&f), 0);
}

#[test]
fn non_builder_observe_and_pinned_follows_refuse_before_calling_cargo() {
    use ark_core::declaration::{Follow, FollowMode};

    for follow in [
        Follow {
            channel: "bin:epr".into(),
            mode: FollowMode::Observe,
            pin: None,
        },
        Follow {
            channel: "bin:epr".into(),
            mode: FollowMode::Apply,
            pin: Some("bafyreifixturepin".into()),
        },
    ] {
        let f = follow_fixture_without_release();
        let refusal = f
            .store
            .follow_declared_for_build(
                f.tmp.path(),
                None,
                &follow,
                &FollowBuild::not_builder("carrier", "a builder device"),
            )
            .unwrap_err();

        assert_eq!(refusal.kind, "not-a-builder");
        assert_eq!(cargo_build_calls(&f), 0);
    }
}

#[test]
fn following_a_paired_declaration_upgrades_same_commit_legacy_custody() {
    use ark_core::declaration::{Follow, FollowMode};
    let mut f = Fixture::new("epr");
    let mut old = f.release("old-single");
    f.land(&old).unwrap();
    f.store
        .pin(&identity("existing"), None, false, None)
        .unwrap();
    f.store.config.bins.push("bin-launch".into());
    let pair = f.release("new-pair");
    // An old worker may ingest its single-file release after a new gate has
    // already ingested the pair for this same source commit.
    old.provenance.ingested_at = "2099-01-01T00:00:00Z".into();
    f.store.save(&old).unwrap();
    f.store
        .follow_declared(
            f.tmp.path(),
            None,
            &Follow {
                channel: "bin:epr".into(),
                mode: FollowMode::Apply,
                pin: None,
            },
        )
        .unwrap();
    assert_eq!(f.store.head("current"), Some(pair.cid.clone()));
    f.store
        .follow_declared(
            f.tmp.path(),
            None,
            &Follow {
                channel: "bin:epr".into(),
                mode: FollowMode::Apply,
                pin: Some(pair.cid.clone()),
            },
        )
        .unwrap();
    assert_eq!(f.store.head("current"), Some(pair.cid));
    assert_eq!(
        f.store.existing_pin(&identity("existing")).unwrap().cid,
        old.cid
    );
    assert!(f.store.verified(&old.cid));
}

#[test]
fn declared_apply_follow_cannot_rebase_a_non_descendant() {
    use ark_core::declaration::{Follow, FollowMode};
    let f = Fixture::new("epr");
    let old = f.release("declared-old-lineage");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let candidate = f.release("declared-rebased-lineage");
    f.state.lock().unwrap().descended = false;

    let error = f
        .store
        .follow_declared(
            f.tmp.path(),
            None,
            &Follow {
                channel: "bin:epr".into(),
                mode: FollowMode::Apply,
                pin: Some(candidate.cid.clone()),
            },
        )
        .unwrap_err();

    assert_eq!(error.kind, "non-descendant");
    assert_eq!(f.store.head("current"), Some(old.cid));
    let candidate = f.store.record(&candidate.cid).unwrap();
    assert_eq!(candidate.ring, "dev-context");
    assert!(!candidate.extra.contains_key("rebasedFrom"));
}

#[test]
fn observe_verifies_without_landing_and_pin_refuses_another_release() {
    use ark_core::declaration::{Follow, FollowMode};
    let f = Fixture::new("epr");
    let old = f.release("old");
    f.land(&old).unwrap();
    f.state.lock().unwrap().head = "b".repeat(40);
    let new = f.release("new");
    let mut follow = Follow {
        channel: "bin:epr".into(),
        mode: FollowMode::Observe,
        pin: None,
    };
    let result = f
        .store
        .follow_declared(f.tmp.path(), None, &follow)
        .unwrap();
    assert_eq!(result["observed"], new.cid);
    assert_eq!(result["followed"], false);
    assert_eq!(f.store.head("current"), Some(old.cid.clone()));
    follow.mode = FollowMode::Canary;
    follow.pin = Some(old.cid.clone());
    assert_eq!(
        f.store
            .follow_declared(f.tmp.path(), None, &follow)
            .unwrap_err()
            .kind,
        "release-pin-mismatch"
    );
    assert_eq!(f.store.head("current"), Some(old.cid));
    follow.pin = Some(new.cid.clone());
    f.store
        .follow_declared(f.tmp.path(), None, &follow)
        .unwrap();
    assert_eq!(f.store.head("current"), Some(new.cid));
}

#[test]
fn epr_release_carries_its_launcher_and_resolves_from_explicit_custody() {
    let mut f = Fixture::new("epr");
    f.registry.tools.get_mut("epr").unwrap()["bins"] = json!(["epr", "bin-launch"]);
    f.store = Store::new(f.tmp.path().join("store"), "epr", &f.registry)
        .unwrap()
        .with_runner(Arc::new(Fake {
            root: f.tmp.path().into(),
            state: f.state.clone(),
            tool: "epr".into(),
        }));
    let release = f.release("pair");
    f.land(&release).unwrap();
    let launcher = f.store.landed_launcher().unwrap();
    assert_eq!(launcher, f.store.root.join(&release.cid).join("bin-launch"));
    assert_eq!(f.store.current_artifact().unwrap().0, release.cid);
    let executable = f.store.root.join(&release.cid).join("epr");
    assert_eq!(f.store.executable_cid(&executable).unwrap(), release.cid);
    let proc = f.path("proc");
    proc_entry(&proc, 42, 1, "epr", 77);
    f.store
        .record_running_daemon(&executable, 42, &proc, None)
        .unwrap();
    assert_eq!(
        f.store.live_daemons(&proc).unwrap()[0]
            .running_cid
            .as_deref(),
        Some(release.cid.as_str())
    );
    // Corrupting the landed launcher invalidates the complete release, including epr.
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&launcher, b"wrong bytes").unwrap();
    assert!(f.store.landed_launcher().is_err());
    assert!(f.store.current_artifact().is_err());
}

#[test]
fn bootstrap_upgrades_same_commit_legacy_current_to_complete_inventory() {
    let mut f = Fixture::new("epr");
    let old = f.release("epr-only");
    f.land(&old).unwrap();
    f.store.config.bins.push("bin-launch".into());
    let pair = f.release("complete-pair");
    assert!(
        f.store.verified(&old.cid),
        "the epr-only current still verifies"
    );
    f.store.bootstrap(f.tmp.path(), None).unwrap();
    assert_eq!(f.store.head("current"), Some(pair.cid));
}

#[test]
fn historical_pin_resolves_but_land_and_bootstrap_require_full_inventory() {
    let mut f = Fixture::new("epr");
    let old = f.release("legacy-only");
    f.land(&old).unwrap();
    f.store
        .pin(&identity("old-session"), None, false, None)
        .unwrap();
    f.store.config.bins.push("bin-launch".into());
    assert!(f.store.verified(&old.cid));
    assert!(f
        .store
        .resolve(None, Some(&identity("old-session")), &|_| None, false)
        .is_ok());
    assert_eq!(f.land(&old).unwrap_err().kind, "candidate-absent");
    assert_eq!(
        f.store.landed_launcher().unwrap_err().kind,
        "launcher-absent"
    );
    fs::remove_file(f.store.root.join("current.json")).unwrap();
    fs::remove_file(f.store.root.join("current")).unwrap();
    assert!(f.store.bootstrap(f.tmp.path(), None).is_err());
    assert!(f.store.head("current").is_none());
    let pair = f.release("complete-pair");
    f.store.bootstrap(f.tmp.path(), None).unwrap();
    assert_eq!(f.store.head("current"), Some(pair.cid));
    assert_eq!(
        f.store.existing_pin(&identity("old-session")).unwrap().cid,
        old.cid
    );
}

#[test]
fn a_return_to_an_earlier_head_has_a_distinct_landing_transition() {
    let f = Fixture::new("epr");
    let a = f.release("return-a");
    let b = f.release("return-b");
    f.land(&a).unwrap();
    let first: Value = read_json(&f.store.root.join("current.json")).unwrap();
    assert!(first["landedAt"].as_str().unwrap().contains('.'));
    f.land(&b).unwrap();
    f.store
        .land(&a.cid, &f.commit(), f.tmp.path(), Transition::Revert)
        .unwrap();
    let returned: Value = read_json(&f.store.root.join("current.json")).unwrap();
    assert_eq!(first["cid"], returned["cid"]);
    assert_ne!(first["landedAt"], returned["landedAt"]);
}

#[test]
fn repeated_landings_preserve_the_head_and_notice_only_transitions() {
    let f = Fixture::new("epr");
    let a = f.release("notice-a");
    let b = f.release("notice-b");
    let c = f.release("notice-c");
    f.land(&a).unwrap();
    f.store
        .pin(&identity("notice-session"), None, false, None)
        .unwrap();
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../genesis/agentic/bin-head-notice.py");
    let notice = || {
        let output = std::process::Command::new("python3").arg("-c").arg(
            "import importlib.util,sys; s=importlib.util.spec_from_file_location('notice',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); print(len(m.notices(sys.argv[2], 'notice-session')))"
        ).arg(&script).arg(f.store.root.parent().unwrap()).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .trim()
            .parse::<usize>()
            .unwrap()
    };
    // The notice adapter addresses <BIN_STORE>/epr, while this native fixture uses store/.
    std::os::unix::fs::symlink(&f.store.root, f.store.root.parent().unwrap().join("epr")).unwrap();
    f.land(&b).unwrap();
    let head = fs::read(f.store.root.join("current.json")).unwrap();
    let release = f.store.record(&b.cid).unwrap();
    assert_eq!(notice(), 1);
    for mode in [
        ark_core::declaration::FollowMode::Apply,
        ark_core::declaration::FollowMode::Canary,
    ] {
        f.land(&b).unwrap();
        f.store
            .follow_declared(
                f.tmp.path(),
                None,
                &ark_core::declaration::Follow {
                    channel: "bin:epr".into(),
                    mode,
                    pin: Some(b.cid.clone()),
                },
            )
            .unwrap();
        assert_eq!(fs::read(f.store.root.join("current.json")).unwrap(), head);
        assert_eq!(f.store.record(&b.cid).unwrap().ring, release.ring);
        assert_eq!(notice(), 0);
    }
    f.land(&c).unwrap(); // no prompt while C is current
    f.store
        .land(&b.cid, &f.commit(), f.tmp.path(), Transition::Revert)
        .unwrap();
    assert_eq!(notice(), 1);
    assert_eq!(notice(), 0);
}

#[test]
fn release_cid_of_names_what_ingest_records_without_writing_anything() {
    let f = Fixture::new("epr");
    // The shipped two-bin epr release, sharing the fixture's fake runner.
    let mut registry = f.registry.clone();
    registry.tools.get_mut("epr").unwrap()["bins"] = json!(["epr", "bin-launch"]);
    let runner = Arc::new(Fake {
        root: f.tmp.path().into(),
        state: f.state.clone(),
        tool: "epr".into(),
    });
    let store = Store::new(f.path("two"), "epr", &registry)
        .unwrap()
        .with_runner(runner);
    let drawn = f.path("drawn");
    fs::create_dir_all(&drawn).unwrap();
    for name in ["epr", "bin-launch"] {
        atomic_bytes(
            &drawn.join(name),
            format!("#!/bin/sh\n# drawn {name}\nexit 0\n").as_bytes(),
            0o755,
        )
        .unwrap();
    }
    let listing = |dir: &Path| -> Vec<PathBuf> {
        let mut paths: Vec<_> = fs::read_dir(dir)
            .map(|d| d.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default();
        paths.sort();
        paths
    };
    let before = listing(store.root());
    let promised = store.release_cid_of(&drawn).unwrap();
    assert_eq!(
        listing(store.root()),
        before,
        "computing the CID writes nothing"
    );

    let commit = f.commit();
    assert!(!store.holds_verified_for(&commit));
    let release = store
        .ingest(
            &drawn.join("epr"),
            &IngestOptions {
                source_commit: Some(commit.clone()),
                tree_clean: Some(true),
                gate_run: Some("sibling:did:key:z6Mksibling".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        release.cid, promised,
        "ingest records the CID promised before it"
    );
    assert!(store.holds_verified_for(&commit));
    assert!(
        !store.holds_verified_for(&"b".repeat(40)),
        "another commit is not held"
    );

    atomic_bytes(&drawn.join("bin-launch"), b"#!/bin/sh\n# other\n", 0o755).unwrap();
    assert_ne!(
        store.release_cid_of(&drawn).unwrap(),
        promised,
        "other bytes, other release"
    );
    fs::remove_file(drawn.join("bin-launch")).unwrap();
    assert_eq!(
        store.release_cid_of(&drawn).unwrap_err().kind,
        "binary-unusable",
        "a missing bin is refused, never hashed as absent"
    );
}

fn derivation_keys() -> BTreeMap<String, String> {
    BTreeMap::from([("epr".into(), "bafkr-derivation-epr".into())])
}

fn store_listing(root: &Path) -> Vec<PathBuf> {
    let mut paths = children(root);
    paths.sort();
    paths
}

#[test]
fn annotate_derivation_keys_changes_only_the_release_annotation() {
    let f = Fixture::new("epr");
    let ordinary = f.release("producer-release");
    let record = f.store.artifact(&ordinary.cid).unwrap().join("record.json");
    let before = fs::read(&record).unwrap();
    let before_listing = store_listing(f.store.root());
    let annotated = f
        .store
        .annotate_derivation_keys(&ordinary.cid, derivation_keys(), &f.commit(), f.tmp.path())
        .unwrap();
    assert_eq!(annotated.rcid, ordinary.rcid);
    assert_eq!(annotated.cid, ordinary.cid);
    let value = serde_json::to_value(&annotated).unwrap();
    assert_eq!(
        value["annotations"]["derivationKeys"],
        json!({
            "keys": {
                "epr": "bafkr-derivation-epr"
            },
            "coveredByRcid": false,
            "source": "producer"
        })
    );
    let stored: Value = read_json(&record).unwrap();
    assert_eq!(stored["annotations"], value["annotations"]);
    let mut without_annotation: Release = read_json(&record).unwrap();
    without_annotation.annotations = None;
    assert_eq!(
        serde_json::to_vec(&without_annotation).unwrap(),
        before,
        "record.json is otherwise byte-identical"
    );
    assert_eq!(
        serde_json::to_value(&annotated.sources).unwrap(),
        serde_json::to_value(&ordinary.sources).unwrap()
    );
    assert_eq!(
        annotated.provenance.source_commit,
        ordinary.provenance.source_commit
    );
    assert_eq!(
        annotated.provenance.tree_clean,
        ordinary.provenance.tree_clean
    );
    assert_eq!(annotated.provenance.gate_run, ordinary.provenance.gate_run);
    assert_eq!(
        annotated.provenance.ingested_at,
        ordinary.provenance.ingested_at
    );
    assert_eq!(store_listing(f.store.root()), before_listing);
}

#[test]
fn annotate_refuses_a_release_that_is_not_held_without_writing() {
    let f = Fixture::new("epr");
    let missing = BlobCid::compute_bytes(b"not held").to_string();
    let before_listing = store_listing(f.store.root());
    let error = f
        .store
        .annotate_derivation_keys(&missing, derivation_keys(), &f.commit(), f.tmp.path())
        .unwrap_err();
    assert_eq!(error.kind, "release-not-held");
    assert!(!f.store.root().join(missing).join("record.json").exists());
    assert_eq!(store_listing(f.store.root()), before_listing);
}

#[test]
fn annotate_refuses_when_head_moved_without_changing_the_record() {
    let f = Fixture::new("epr");
    let release = f.release("head-moved");
    let record = f.store.artifact(&release.cid).unwrap().join("record.json");
    let before = fs::read(&record).unwrap();
    let expected = f.commit();
    f.state.lock().unwrap().head = "b".repeat(40);
    let error = f
        .store
        .annotate_derivation_keys(&release.cid, derivation_keys(), &expected, f.tmp.path())
        .unwrap_err();
    assert_eq!(error.kind, "source-head-moved");
    assert_eq!(fs::read(record).unwrap(), before);
}

#[test]
fn annotate_refuses_keys_that_do_not_exactly_match_bins_without_changing_the_record() {
    let f = Fixture::new("epr");
    let release = f.release("bad-keys");
    let record = f.store.artifact(&release.cid).unwrap().join("record.json");
    let before = fs::read(&record).unwrap();
    for keys in [
        BTreeMap::new(),
        BTreeMap::from([("epr".into(), " ".into())]),
        BTreeMap::from([
            ("epr".into(), "bafkr-input".into()),
            ("other".into(), "bafkr-other".into()),
        ]),
    ] {
        let error = f
            .store
            .annotate_derivation_keys(&release.cid, keys, &f.commit(), f.tmp.path())
            .unwrap_err();
        assert_eq!(error.kind, "derivation-keys-invalid");
        assert_eq!(fs::read(&record).unwrap(), before);
    }
}

#[test]
fn annotate_repeats_the_same_keys_as_a_byte_identical_noop() {
    let f = Fixture::new("epr");
    let release = f.release("repeat-keys");
    f.store
        .annotate_derivation_keys(&release.cid, derivation_keys(), &f.commit(), f.tmp.path())
        .unwrap();
    let record = f.store.artifact(&release.cid).unwrap().join("record.json");
    let before = fs::read(&record).unwrap();
    f.store
        .annotate_derivation_keys(&release.cid, derivation_keys(), &f.commit(), f.tmp.path())
        .unwrap();
    assert_eq!(fs::read(record).unwrap(), before);
}

#[test]
fn annotate_refuses_different_keys_on_an_annotated_release_without_changing_the_record() {
    let f = Fixture::new("epr");
    let release = f.release("different-keys");
    f.store
        .annotate_derivation_keys(&release.cid, derivation_keys(), &f.commit(), f.tmp.path())
        .unwrap();
    let record = f.store.artifact(&release.cid).unwrap().join("record.json");
    let before = fs::read(&record).unwrap();
    let different = BTreeMap::from([("epr".into(), "bafkr-different".into())]);
    let error = f
        .store
        .annotate_derivation_keys(&release.cid, different, &f.commit(), f.tmp.path())
        .unwrap_err();
    assert_eq!(error.kind, "derivation-keys-conflict");
    assert_eq!(fs::read(record).unwrap(), before);
}

#[test]
fn old_release_record_without_annotations_round_trips_unchanged() {
    let old = json!({
        "cid": "bafkr-old",
        "rcid": "bafkr-old",
        "tool": "epr",
        "bins": {"epr": "bafkr-old"},
        "version": "fixture",
        "sourceCommit": "a".repeat(40),
        "treeClean": true,
        "gateRun": "fixture",
        "ingestedAt": "2026-11-26T00:00:00Z",
        "sources": [],
        "ring": "dev-context",
        "attestations": {}
    });
    let release: Release = serde_json::from_value(old.clone()).unwrap();
    assert!(release.annotations.is_none());
    assert_eq!(serde_json::to_value(release).unwrap(), old);
}

#[test]
fn local_build_release_records_no_derivation_annotations() {
    let f = Fixture::new("epr");
    f.state.lock().unwrap().build_success = true;
    let mut attempts = Vec::new();
    let release = f
        .store
        .build_release(
            f.tmp.path(),
            &f.commit(),
            "build-test",
            &mut attempts,
            &|_| None,
        )
        .unwrap();
    assert!(release.annotations.is_none());
}

#[test]
fn older_epr_reads_and_verifies_release_with_uncovered_derivation_keys() {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OlderRelease {
        cid: String,
        bins: BTreeMap<String, String>,
        #[serde(flatten)]
        extra: serde_json::Map<String, Value>,
    }
    let f = Fixture::new("epr");
    let release = f.release("compat-epr");
    f.store
        .annotate_derivation_keys(
            &release.cid,
            BTreeMap::from([("epr".into(), "bafkr-compat-input".into())]),
            &f.commit(),
            f.tmp.path(),
        )
        .unwrap();
    let record: Value =
        read_json(&f.store.artifact(&release.cid).unwrap().join("record.json")).unwrap();
    let older: OlderRelease = serde_json::from_value(record).unwrap();
    assert_eq!(older.cid, release.cid);
    assert_eq!(older.bins, release.bins);
    assert_eq!(
        older.extra["annotations"]["derivationKeys"]["keys"]["epr"],
        "bafkr-compat-input"
    );
    assert!(f.store.verified(&release.cid));
}

#[path = "tests_retained.rs"]
mod retained;

#[path = "follow_record/tests.rs"]
mod follow_outcome;

#[test]
fn bootstrap_of_an_unpublished_head_refuses_before_any_compile() {
    // Finding 4: every path out of prepare_declared lands or requires publication, so an
    // unpublished commit used to compile (up to 30 min) and then refuse. It now refuses first.
    let f = Fixture::new("epr");
    f.state.lock().unwrap().published = false;
    let e = f.store.bootstrap(f.tmp.path(), None).unwrap_err();
    assert_eq!(e.kind, "unpublished", "{e:?}");
    assert!(e.detail.contains("nothing built"), "{}", e.detail);
    let calls = f.state.lock().unwrap().calls.clone();
    assert!(
        !calls
            .iter()
            .any(|c| c.program == "cargo" && c.args.first().is_some_and(|a| a == "build")),
        "no cargo build ran: {:?}",
        calls
            .iter()
            .map(|c| (&c.program, &c.args))
            .collect::<Vec<_>>()
    );
    // Published, the same bootstrap reaches the build (which the fake fails).
    f.state.lock().unwrap().published = true;
    let e = f.store.bootstrap(f.tmp.path(), None).unwrap_err();
    assert_eq!(e.kind, "bootstrap-unavailable", "{e:?}");
}
#[test]
fn a_host_with_no_build_target_is_named_as_such() {
    let f = Fixture::new("epr");
    f.state.lock().unwrap().pool_fail = true;
    let e = f
        .store
        .build_target_with(f.tmp.path(), &|_| None)
        .unwrap_err();
    assert_eq!(e.kind, "bootstrap-pool-unavailable");
    f.state.lock().unwrap().pool_fail = false;
    assert!(f.store.build_target_with(f.tmp.path(), &|_| None).is_ok());
}
#[test]
fn the_published_ref_is_named_remote_tracking_first() {
    // Finding 5: which ref made a commit published is reported; the shared branch is preferred
    // over a local one, and a local-only commit is recognisable from the ref named.
    let f = Fixture::new("epr");
    let refs = f.registry.tool("epr").unwrap().source["publishedRef"].clone();
    assert_eq!(refs, json!(["refs/heads/dev", "refs/remotes/origin/dev"]));
    let head = f.commit();
    // Contained in both (the fake's default): the remote-tracking ref is named, though
    // declared second.
    assert_eq!(
        f.store.published_on(f.tmp.path(), &head),
        Ok("refs/remotes/origin/dev".to_owned())
    );
    // Only the local branch holds it: still published, and the ref says so.
    f.state.lock().unwrap().published_ref = Some("refs/heads/dev".into());
    let local = f.store.published_on(f.tmp.path(), &head).unwrap();
    assert_eq!(local, "refs/heads/dev");
    assert!(is_local_ref(&local) && !is_local_ref("refs/remotes/origin/dev"));
}

/// `bin:ark` as the workspace manifest declares it, at `head`, with its sources last changed at
/// `source`.
fn ark_fixture(head: &str, source: &str) -> Fixture {
    let f = Fixture::new("ark");
    {
        let mut state = f.state.lock().unwrap();
        state.head = head.into();
        state.build_success = true;
        for revision in ["HEAD", head, source] {
            state.last_change.insert(revision.into(), source.into());
        }
    }
    f
}

#[test]
fn a_follow_builds_ark_from_the_commit_that_last_changed_its_sources() {
    let (head, source) = ("b".repeat(40), "c".repeat(40));
    let f = ark_fixture(&head, &source);
    let state = f.store.source_state(f.tmp.path()).unwrap();
    assert_eq!(state["head"], source);

    let release = f
        .store
        .build_release(f.tmp.path(), &source, "test", &mut Vec::new(), &|_| None)
        .unwrap();
    assert_eq!(release.provenance.source_commit, source);
    let calls = f.state.lock().unwrap().calls.clone();
    let build = calls
        .iter()
        .find(|c| c.program == "cargo" && c.args[0] == "build")
        .unwrap();
    assert_eq!(
        build.args,
        ["build", "--locked", "--bin", "ark", "--offline"]
    );
    assert!(build.cwd.as_ref().unwrap().ends_with("elohim/ark/cli"));
    assert_eq!(
        build.env.get("ARK_SOURCE_COMMIT"),
        Some(&Some(source.clone()))
    );
    f.store
        .land(&release.cid, &source, f.tmp.path(), Transition::Forward)
        .unwrap();
    assert!(f.store.current_artifact().unwrap().1.ends_with("ark"));
}

#[test]
fn the_store_refuses_an_ark_built_from_another_commit_than_the_one_named() {
    let (head, source) = ("b".repeat(40), "c".repeat(40));
    let f = ark_fixture(&head, &source);
    let binary = f.tmp.path().join("ark");
    for body in [
        ark_script(&head),
        ark_script("unknown"),
        b"ark 0.0.0\n".to_vec(),
    ] {
        atomic_bytes(&binary, &body, 0o755).unwrap();
        let refusal = f
            .store
            .ingest(
                &binary,
                &IngestOptions {
                    source_commit: Some(source.clone()),
                    tree_clean: Some(true),
                    gate_run: Some("test".into()),
                    ..Default::default()
                },
            )
            .unwrap_err();
        assert_eq!(refusal.kind, "source-mismatch");
        assert_eq!(
            refusal.detail,
            format!("ark --version does not report source HEAD: {source}")
        );
    }
    assert!(f.store.head("current").is_none());
}

/// The tool answers for a full commit only, so nothing shorter may claim a clean tree. An
/// adopted binary, whose source nobody knows, claims none.
#[test]
fn a_clean_source_is_named_by_its_full_commit() {
    let source = "c".repeat(40);
    let f = ark_fixture(&"b".repeat(40), &source);
    let binary = f.tmp.path().join("ark");
    atomic_bytes(&binary, &ark_script("unknown"), 0o755).unwrap();
    let ingest = |commit: &str, clean| {
        let options = IngestOptions {
            source_commit: Some(commit.into()),
            tree_clean: Some(clean),
            gate_run: Some("test".into()),
            ..Default::default()
        };
        f.store.ingest(&binary, &options)
    };
    for commit in ["unknown", &source[..12], &format!("{source} "), ""] {
        assert_eq!(
            ingest(commit, true).unwrap_err().kind,
            "source-commit-invalid",
            "{commit:?}"
        );
    }
    let adopted = ingest("unknown", false).unwrap();
    assert!(!adopted.provenance.tree_clean);
}

/// The build reads the tree for minutes. One whose sources were edited meanwhile is no build of
/// the clean commit it began at.
#[test]
fn an_edit_during_the_build_registers_nothing() {
    let source = "c".repeat(40);
    let f = ark_fixture(&"b".repeat(40), &source);
    f.state.lock().unwrap().edited_in_build = true;
    let refusal = f
        .store
        .build_release(f.tmp.path(), &source, "test", &mut Vec::new(), &|_| None)
        .unwrap_err();
    assert_eq!(refusal.kind, "source-changed");
    assert!(f.store.records().is_empty());
}

#[test]
fn a_later_commit_that_left_the_sources_alone_built_the_same_ark() {
    let (head, source) = ("b".repeat(40), "c".repeat(40));
    let f = ark_fixture(&head, &source);
    let repo = f.tmp.path();
    assert!(f.store.built_from(repo, &source, &source));
    assert!(f.store.built_from(repo, &head, &source));
    assert!(!f.store.built_from(repo, &head, &"d".repeat(40)));
    // Unknown here, and not a commit at all.
    assert!(!f.store.built_from(repo, &"e".repeat(40), &source));
    assert!(!f.store.built_from(repo, "--output=x", &source));
    // epr names the checkout's HEAD: only the exact commit is its own.
    let epr = Fixture::new("epr");
    assert!(!epr.store.built_from(repo, &head, &source));
}

#[test]
fn gc_keeps_the_release_a_live_process_executes() {
    let f = Fixture::new("epr");
    let running = f.release("still-running");
    age(&f, &running, "2026-01-01T00:00:00Z");
    let at = parse_time("2026-11-26T00:00:00Z");
    let exe = f.path("proc/7/exe");
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    let held = f.store.root.canonicalize().unwrap().join(&running.cid);
    std::os::unix::fs::symlink(held.join("epr"), &exe).unwrap();
    let kept = f.store.gc(&f.path("proc"), at).unwrap();
    assert_eq!(kept["removed"], json!([]));

    fs::remove_file(&exe).unwrap();
    let removed = f.store.gc(&f.path("proc"), at).unwrap();
    assert_eq!(removed["removed"], json!([running.cid]));
}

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
    {
        let mut state = f.state.lock().unwrap();
        state.build_success = true;
        state.producer = producer_says(true, &format!("a note\n[gate] {}\n", produced()), "");
    }
    f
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
    assert_eq!(producer.timeout, Duration::from_secs(300));
    let target = f.path("target").display().to_string();
    assert_eq!(producer.env["CARGO_TARGET_DIR"], Some(target));
    let held = f.store.root.join(&release.cid).join("epr");
    assert_eq!(
        producer.env["EPR_PRODUCER_BIN"],
        Some(held.display().to_string())
    );
    // The producer records the CARGO_* values it sees, so it is handed no credential.
    assert_eq!(producer.env["CARGO_REGISTRIES_ELOHIM_TOKEN"], None);
    assert_eq!(producer.env["NPM_TOKEN"], None);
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
fn an_offer_withholds_credentials_and_keeps_the_build_variables() {
    for (name, value) in [
        ("NPM_TOKEN", "x"),
        ("CARGO_REGISTRY_TOKEN", "x"),
        ("CARGO_REGISTRIES_ELOHIM_TOKEN", "x"),
        ("CARGO_REGISTRIES_OTHER_SECRET_KEY", "x"),
        ("CARGO_REGISTRIES_OTHER_CREDENTIAL_PROVIDER", "x"),
        ("CARGO_REGISTRIES_OTHER_PASSWORD", "x"),
        ("RUST_UPLOAD_TOKEN", "x"),
        ("CARGO_HTTP_PROXY", "http://user:x@proxy.invalid:8080"),
        ("RUSTUP_DIST_SERVER", "https://x@dist.invalid/"),
    ] {
        assert!(offer::is_credential(name, value), "{name}");
    }
    for (name, value) in [
        ("CARGO_TARGET_DIR", "/pool/user@host"),
        (
            "CARGO_REGISTRIES_ELOHIM_INDEX",
            "sparse+https://registry.invalid/a@b",
        ),
        ("CARGO_HTTP_PROXY", "http://proxy.invalid:8080"),
        ("RUSTUP_TOOLCHAIN", "1.100.0"),
        ("CFLAGS_x86_64_unknown_linux_gnu", "-march=x86-64"),
    ] {
        assert!(!offer::is_credential(name, value), "{name}");
    }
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
