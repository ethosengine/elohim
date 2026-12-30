//! Fail-open arrival orchestration. Long custody work runs in a detached, device-locked worker.
use elohim_device_runtime::{
    bin_store::{PeerServing, Refusal, Registry, Store},
    flock::Flock,
    session,
};
use std::{
    fs,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, Refusal>;
fn call(root: &Path, tool: &str, verb: &str) -> Result<String> {
    crate::bin::execute(&[
        verb.into(),
        "--tool".into(),
        tool.into(),
        "--repo".into(),
        root.display().to_string(),
    ])
}
fn each_tool(root: &Path, long: bool) -> Result<()> {
    let registry = Registry::discover()?;
    let manifest = super::declaration::store(None, None, None)
        .and_then(|s| s.read().map_err(|e| e.to_string()))
        .map_err(|detail| Refusal {
            kind: "manifest-read".into(),
            detail,
        })?;
    let skipped = std::env::var("BIN_STORE_SKIP_TOOLS").unwrap_or_default();
    let mut moved = Vec::new();
    let mut build_role = None;
    for tool in registry
        .tools
        .keys()
        .filter(|tool| !skipped.split(',').any(|s| s == *tool))
    {
        let Some(follow) = manifest
            .follows
            .iter()
            .find(|f| f.channel == format!("bin:{tool}"))
        else {
            continue;
        };
        let build_role = build_role.get_or_insert_with(|| {
            let role = crate::bin::local_build_role();
            role.warn_if_unknown();
            role
        });
        let current = || {
            Store::from_environment(tool, &registry)
                .and_then(|store| store.current_artifact())
                .ok()
                .map(|(cid, _)| cid)
        };
        let before = current();
        // Trials belong to the detached worker. Never block the session-start hook.
        #[cfg(feature = "peer")]
        if !long
            && tool == "epr"
            && before.is_some()
            && super::supervise::peer_trial_available(root)
        {
            continue;
        }
        let result = (|| {
            let store = crate::bin::payload_store_configured(
                Store::from_environment(tool, &registry)?,
                tool,
            )?
            .with_peer_serving(if crate::bin::declares_peer_serve(&manifest, tool) {
                PeerServing::Required
            } else {
                PeerServing::Tolerated
            });
            if follow.mode == ark_core::declaration::FollowMode::Observe {
                if long {
                    let source = crate::bin::sibling::fallback_source(tool);
                    let build = build_role.follow_build(&source);
                    store.follow_declared_for_build(root, None, follow, &build)?;
                }
                return Ok(());
            }
            if !long
                && !store
                    .status(&session::resolve(), None, false, &|k| std::env::var(k).ok())?
                    .verified_current
            {
                return Ok(());
            }
            if follow.pin.is_some() {
                if long {
                    #[cfg(feature = "peer")]
                    let store =
                        super::updates::trial::arrival(store.clone(), root, follow.pin.as_deref())
                            .map_err(|detail| Refusal {
                                kind: "trial-refused".into(),
                                detail,
                            })?;
                    let source = crate::bin::sibling::fallback_source(tool);
                    let build = build_role.follow_build(&source);
                    store.follow_declared_for_build(root, None, follow, &build)?;
                }
                // A pinned apply/canary must install the launcher from the matching landed
                // release; bootstrap would be an unconstrained adoption before that check.
                call(root, tool, "install-launcher")?;
                store.status(&session::resolve(), None, true, &|k| std::env::var(k).ok())?;
                return Ok(());
            }
            if !maintain(long, &mut |verb| call(root, tool, verb), &mut |line| {
                eprintln!("{tool} arrival: {line}")
            })? {
                return Ok(());
            }
            store.status(&session::resolve(), None, true, &|k| std::env::var(k).ok())?;
            Ok::<_, Refusal>(())
        })();
        if let Err(error) = result {
            eprintln!("{tool} arrival (continuing): {error}");
        }
        let after = current();
        if after.is_some() && after != before {
            moved.push(tool.clone());
        }
    }
    after_moves(
        &moved,
        super::supervise::child_behind(root),
        &manifest,
        &mut || super::supervise::after_landing(root),
        &mut |line| eprintln!("device arrival: {line}"),
    );
    Ok(())
}

/// A follow that moved the current of a tool a declared process runs asks the supervisor
/// once: ark resolves `bin:` only at spawn, so a running child stays on the old bytes until
/// supervise restarts it. `behind` is a supervised child already on older bytes than current,
/// which is what a current moved outside arrival leaves: it asks once too. Nothing moved and
/// nothing behind, or nothing declared on what moved, asks nothing.
fn after_moves(
    moved: &[String],
    behind: bool,
    head: &ark_core::RuntimeManifest,
    supervise: &mut impl FnMut() -> std::result::Result<(), String>,
    say: &mut impl FnMut(String),
) -> bool {
    // Every declared process runs under the ark.
    let runs = |tool: &String| {
        head.processes.iter().any(|p| {
            tool == super::supervise::ARK_TOOL || {
                matches!(&p.artifact, ark_core::ArtifactRef::Channel { channel_id }
                if channel_id.strip_prefix("bin:") == Some(tool.as_str()))
            }
        })
    };
    let landed: Vec<_> = moved.iter().filter(|tool| runs(tool)).cloned().collect();
    if landed.is_empty() && !behind {
        return false;
    }
    say(if landed.is_empty() {
        "a supervised child runs older bytes than current; asking the device ark to restart it"
            .to_owned()
    } else {
        format!(
            "{} moved; asking the device ark to run it",
            landed.join(", ")
        )
    });
    if let Err(error) = supervise() {
        say(format!("supervise (continuing): {error}"));
    }
    true
}
/// Heal already available heads before returning; queue builds without holding the hook's pipes.
pub(super) fn start(root: &Path) -> Result<()> {
    super::declaration::apply_at_arrival().map_err(|detail| Refusal {
        kind: "manifest-apply".into(),
        detail,
    })?;
    each_tool(root, false)?;
    let dir = worker_dir()?;
    fs::create_dir_all(&dir)?;
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("arrival.log"))?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["device", "arrive", "--worker", "--root"])
        .arg(root)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .process_group(0);
    // Carry the original session's identity; a detached worker must not acquire a new TTY pin.
    let identity = session::resolve();
    if let Some(session) = identity.session {
        command.env("ELOHIM_SESSION_ID", session);
    }
    if let Some(owner) = identity.owner_pid {
        command.env("ELOHIM_SESSION_OWNER_PID", owner.to_string());
    }
    command.spawn()?;
    Ok(())
}
pub(super) fn worker_dir() -> Result<std::path::PathBuf> {
    let key = crate::device_key::resolve_path()?;
    key.parent()
        .map(|p| p.join("arrival"))
        .ok_or_else(|| Refusal {
            kind: "arrival-path".into(),
            detail: "device key has no parent directory".into(),
        })
}
/// Held while this device chooses or lands a tool.
pub(super) const WORKER_LOCK: &str = "worker.lock";
/// Take one of the arrival directory's locks without waiting; `None` when another process holds
/// it. Any refusal to lock reads as another holder.
pub(super) fn try_lock(dir: &Path, name: &str) -> std::io::Result<Option<Flock>> {
    fs::create_dir_all(dir)?;
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))?;
    Ok(Flock::try_exclusive(file)
        .ok()
        .and_then(std::result::Result::ok))
}
/// A read-only updater briefly probes this same lock. Give it a chance to
/// finish before treating a busy lock as an installer. Only the detached
/// worker waits, and a real installation still excludes this worker.
fn worker_lock(dir: &Path, pause: impl FnOnce()) -> std::io::Result<Option<Flock>> {
    if let Some(lock) = try_lock(dir, WORKER_LOCK)? {
        return Ok(Some(lock));
    }
    pause();
    try_lock(dir, WORKER_LOCK)
}

/// Serialize long work across runtimes on this device; kernel lock release survives worker death.
/// The worker unlocks when it finishes rather than leaving the release to the close, which a
/// child it forked could still hold a copy of until its `exec`.
pub(super) fn work(root: &Path) -> Result<()> {
    let Some(_held) = worker_lock(&worker_dir()?, || {
        std::thread::sleep(std::time::Duration::from_millis(25))
    })?
    else {
        eprintln!("device arrival: another worker is already following tools");
        return Ok(());
    };
    each_tool(root, true)
}

fn maintain(
    long: bool,
    run: &mut impl FnMut(&str) -> Result<String>,
    say: &mut impl FnMut(String),
) -> Result<bool> {
    if long {
        if let Err(error) = run("bootstrap") {
            say(format!(
                "no verified head; launcher left untouched: {error}"
            ));
            return Ok(false);
        }
        if let Err(error) = run("follow") {
            say(format!("could not follow; landed head stays: {error}"));
        }
    }
    run("install-launcher")?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn exercise(fail: &str) -> (Vec<String>, bool, Vec<String>) {
        let mut calls = Vec::new();
        let mut lines = Vec::new();
        let result = maintain(
            true,
            &mut |verb| {
                calls.push(verb.to_string());
                if verb == fail {
                    Err(Refusal {
                        kind: "fixture".into(),
                        detail: "unavailable".into(),
                    })
                } else {
                    Ok(String::new())
                }
            },
            &mut |line| lines.push(line),
        );
        (calls, result.unwrap_or(false), lines)
    }
    #[test]
    fn a_probe_does_not_cost_the_arrival_its_turn() {
        let dir = tempfile::tempdir().unwrap();
        let probe = try_lock(dir.path(), WORKER_LOCK).unwrap().unwrap();
        let held = worker_lock(dir.path(), || drop(probe)).unwrap().unwrap();
        assert!(worker_lock(dir.path(), || {}).unwrap().is_none());
        drop(held);
        assert!(worker_lock(dir.path(), || panic!("free lock"))
            .unwrap()
            .is_some());
    }

    #[test]
    fn bootstrap_refusal_never_installs() {
        let (calls, installed, lines) = exercise("bootstrap");
        assert_eq!(calls, ["bootstrap"]);
        assert!(!installed);
        assert!(lines[0].contains("launcher left untouched"));
    }
    #[test]
    fn follow_failure_keeps_installation_and_all_steps_remain_native() {
        let (calls, installed, lines) = exercise("follow");
        assert_eq!(calls, ["bootstrap", "follow", "install-launcher"]);
        assert!(installed);
        assert!(lines[0].contains("landed head stays"));
    }
    #[test]
    fn installation_failure_is_reported_without_claiming_success() {
        assert!(!exercise("install-launcher").1);
    }
    fn head_running(tools: &[&str]) -> ark_core::RuntimeManifest {
        let mut head = elohim_device_runtime::manifest_store::workspace_base().unwrap();
        head.processes.clear();
        for tool in tools {
            head = ark_core::declaration::supersede(
                &head,
                ark_core::declaration::ManifestAct::Run {
                    tool: (*tool).into(),
                    stop: false,
                    launch: ark_core::declaration::RunLaunch::default(),
                },
            )
            .unwrap();
        }
        head
    }
    fn asks(moved: &[&str], head: &ark_core::RuntimeManifest, fails: bool) -> (u32, Vec<String>) {
        asks_behind(moved, false, head, fails)
    }
    fn asks_behind(
        moved: &[&str],
        behind: bool,
        head: &ark_core::RuntimeManifest,
        fails: bool,
    ) -> (u32, Vec<String>) {
        let moved: Vec<String> = moved.iter().map(|t| (*t).to_owned()).collect();
        let mut calls = 0;
        let mut lines = Vec::new();
        let asked = after_moves(
            &moved,
            behind,
            head,
            &mut || {
                calls += 1;
                if fails {
                    Err("REFUSED peer-serve-unowned: fixture".into())
                } else {
                    Ok(())
                }
            },
            &mut |line| lines.push(line),
        );
        assert_eq!(asked, calls == 1);
        (calls, lines)
    }
    #[test]
    fn a_moved_epr_asks_the_supervisor_once_only_when_a_process_runs_it() {
        let declared = head_running(&["epr"]);
        let (calls, lines) = asks(&["brit", "epr"], &declared, false);
        assert_eq!(calls, 1);
        assert!(lines[0].starts_with("epr moved"), "{lines:?}");
        // A refusal is reported and arrival goes on.
        let (calls, lines) = asks(&["epr"], &declared, true);
        assert_eq!(calls, 1);
        assert!(lines[1].contains("peer-serve-unowned"), "{lines:?}");
        // Nothing declared, nothing moved, or only an undeclared tool moved: no ask.
        assert_eq!(asks(&["epr"], &head_running(&[]), false).0, 0);
        assert_eq!(asks(&[], &declared, false).0, 0);
        assert_eq!(asks(&["brit"], &declared, false).0, 0);
    }
    #[test]
    fn a_moved_ark_asks_the_supervisor_whatever_the_declared_process_runs() {
        let (calls, lines) = asks(&["ark"], &head_running(&["epr"]), false);
        assert_eq!(calls, 1);
        assert!(lines[0].starts_with("ark moved"), "{lines:?}");
        assert_eq!(asks(&["ark"], &head_running(&[]), false).0, 0);
    }
    #[test]
    fn a_child_left_behind_by_a_move_outside_arrival_asks_the_supervisor_once() {
        let declared = head_running(&["epr"]);
        let (calls, lines) = asks_behind(&[], true, &declared, false);
        assert_eq!(calls, 1);
        assert!(lines[0].contains("older bytes than current"), "{lines:?}");
        // An undeclared tool moving does not hide the child that is behind.
        assert_eq!(asks_behind(&["brit"], true, &declared, false).0, 1);
    }
}
