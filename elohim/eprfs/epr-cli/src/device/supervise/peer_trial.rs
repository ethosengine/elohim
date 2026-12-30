//! A private test of the new peer under Ark. Keep the device peer serving
//! throughout. The candidate and a copy of the incumbent have distinct,
//! single-use identities, isolated stores and a direct loopback link. No
//! authority to change a head is delegated to either of them.

use super::*;
use crate::{actor, device_key::DeviceKey};
use ark_core::{manifest::Restart, ChildSpec, Probe};
use elohim_epr_rea::{atom_cid, ParticipantRow, SidecarRoster};
use eprfs_peer::{HeadTable, PeerKey};
use std::{net::UdpSocket, process::Child};

mod watch;

const WINDOW: Duration = Duration::from_secs(120);
const HANDLE: &str = "trial";
const PEER: &str = "peer";

fn why(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// An unreadable or interrupted supervisor must not allow an arrival to
/// bypass trial by falling back to the legacy path.
pub(crate) fn peer_trial_available(root: &Path) -> bool {
    let data = default_data_root(root);
    match read_record(&data) {
        Ok(None) => false,
        // A clean stop leaves the choice of Ark on disk. It does not
        // provide a supervisor for this arrival. An interrupted handover
        // still needs recovery, and an unreadable passport still refuses.
        Ok(Some(ark))
            if !is_same_process(ark.pid, ark.start_ticks)
                && !cut_off(&data)
                && !receipt::newest(&data)
                    .is_some_and(|row| awaiting_restart(&row, chrono::Utc::now())) =>
        {
            false
        }
        Ok(Some(ark)) => !matches!(read_device_head(None), Ok(head)
            if head.cid().ok().as_ref() == Some(&ark.manifest_cid)
                && declared_peer_serve(&head).is_none()),
        Err(_) => true,
    }
}

/// A supervisor deliberately stopped by a person retains its last record.
/// An overlapping restart is never a reason to force another one.
pub(crate) fn trial_restart_enabled(root: &Path) -> bool {
    let data = default_data_root(root);
    // The replacement peer can start its timer before Ark has observed
    // readiness. Let the external unit finish before judging either head.
    !receipt::newest(&data).is_some_and(|row| awaiting_restart(&row, chrono::Utc::now()))
        && matches!(running(&data), Ok(Some(started)) if settled(&started, None))
        && receipt::restart_on_landing(&main_checkout(root))
}

fn awaiting_restart(row: &receipt::Row, now: chrono::DateTime<chrono::Utc>) -> bool {
    row.outcome == "carried"
        && row
            .at
            .parse::<chrono::DateTime<chrono::Utc>>()
            .is_ok_and(|at| {
                now.signed_duration_since(at)
                    .to_std()
                    .is_ok_and(|age| age < DEFERRED_WAIT)
            })
}

/// The handover unit waits for the caller to exit. A receipt from some
/// other process (or an earlier process at the same pid) cannot defer us.
pub(crate) fn trial_carried(root: &Path) -> bool {
    let Ok(ticks) = recordable_ticks(std::process::id()) else {
        return false;
    };
    let unit = restart_unit_name(std::process::id(), ticks);
    receipt::handed_over(&default_data_root(root), &format!("{unit}.service")).unwrap_or(false)
}

fn settled(ark: &Started, release: Option<&str>) -> bool {
    !ark.was_asked_to_stop()
        && ark.trial.is_none()
        && ark.starting.is_none()
        && !ark
            .set_aside
            .as_ref()
            .is_some_and(|aside| Some(aside.release.as_str()) == release)
}

/// A settled status alone can describe a fallback. Require the bytes the
/// kernel actually executes, then confirm the same peer is still ready.
pub(crate) fn verify_trial_service(root: &Path, name: &str, program: &Path) -> Outcome<()> {
    let data = default_data_root(root);
    let ark = running(&data)?.ok_or("no running device Ark")?;
    let head = read_device_head(None)?;
    if head.cid().map_err(why)? != ark.manifest_cid {
        return Err("running Ark has a different manifest".into());
    }
    let peer = declared_peer_serve(&head).ok_or("no declared peer serve")?;
    let pid = ready_peer(&data, &ark, &peer.name)?;
    let ticks = recordable_ticks(pid)?;
    let release = match name {
        ARK_TOOL => Some(ark_release(&head)?.ok_or("no installed Ark release")?.0),
        "epr" => None,
        _ => return Err(format!("unsupported supervised tool {name}")),
    };
    let running_pid = if name == ARK_TOOL { ark.pid } else { pid };
    let exe = PathBuf::from(format!("/proc/{running_pid}/exe"));
    if file_cid(&exe).map_err(why)? != file_cid(program).map_err(why)? {
        return Err(format!(
            "the running {name} differs from the installed executable"
        ));
    }
    let now = running(&data)?.ok_or("device Ark stopped during verification")?;
    if (ark.pid, ark.start_ticks, &ark.manifest_cid)
        != (now.pid, now.start_ticks, &now.manifest_cid)
        || !settled(&now, release.as_deref())
        || ready_peer(&data, &now, &peer.name)? != pid
        || !is_same_process(pid, ticks)
    {
        return Err("supervisor changed, is unsettled, or set this release aside".into());
    }
    Ok(())
}

fn ready_peer(data: &Path, ark: &Started, peer: &str) -> Outcome<u32> {
    if !is_this_ark(data, ark)
        || !read_record(data)?.is_some_and(|now| {
            now.pid == ark.pid && now.start_ticks == ark.start_ticks && !now.was_asked_to_stop()
        })
    {
        return Err("device Ark stopped or changed during peer trial".into());
    }
    load_passport(data)?
        .filter(|p| p.manifest == ark.manifest_cid)
        .and_then(|p| p.processes.into_iter().find(|p| p.name == peer && p.ready))
        .and_then(|p| p.pid)
        .filter(|pid| proc_ppid(*pid) == Some(ark.pid))
        .ok_or_else(|| "the device peer is not ready under Ark".into())
}

/// Run before the caller rechecks admission and promotes by expected head.
/// An interrupted trial cannot be consumed as a pass. On every invocation
/// require a new observation, even if the same release was tried before.
pub(crate) fn trial_peer(
    root: &Path,
    previous: &str,
    candidate: &str,
    executable: &Path,
) -> Outcome<()> {
    let data = default_data_root(root);
    let store = crate::bin::daemon_store().map_err(why)?;
    let dir = store.root().join("peer-trial");
    create_private_dir(&dir)?;
    let _turn = RestartTurn::take_within(&dir, Duration::ZERO)?;
    clean_interrupted(&dir)?;
    let ark = running(&data)?
        .ok_or("no running device Ark for peer trial; check epr device supervise --status")?;
    let head = read_device_head(None)?;
    if head.cid().map_err(why)? != ark.manifest_cid {
        return Err("the device manifest moved before the peer trial".into());
    }
    let peer = declared_peer_serve(&head).ok_or("no supervised peer serve")?;
    let pid = ready_peer(&data, &ark, &peer.name)?;
    let ticks = recordable_ticks(pid)?;
    let (current, before) = store.current_artifact().map_err(why)?;
    if previous != current
        || previous == candidate
        || file_cid(Path::new(&format!("/proc/{pid}/exe"))).map_err(why)?
            != file_cid(&before).map_err(why)?
    {
        return Err(
            "the serving release differs from the expected predecessor or no change".into(),
        );
    }
    let monitor = || {
        if ready_peer(&data, &ark, &peer.name)? != pid || !is_same_process(pid, ticks) {
            return Err("the previous peer changed during trial".into());
        }
        Ok(())
    };
    let start = epoch_ms();
    let record = |phase: &str, refusal: Option<&String>, proof: Option<&Exchange>| {
        write_atomic(
            &dir.join("last.json"),
            &serde_json::to_vec(&serde_json::json!({
                "previous": previous, "candidate": candidate, "startedAtMs": start,
                "updatedAtMs":epoch_ms(), "windowSeconds": WINDOW.as_secs(),
                "phase":phase, "reason": refusal, "previousPid":pid, "arkPid":ark.pid, "exchange":proof,
            }))
            .map_err(why)?,
        )
    };
    record("observing", None, None)?;
    let result = exercise(
        &dir,
        &PathBuf::from(format!("/proc/{}/exe", ark.pid)),
        &before,
        executable,
        WINDOW,
        monitor,
    );
    if let Err(e) = monitor() {
        let reason = format!("previous service needs recovery: {e}; trial: {result:?}");
        record("recovery-required", Some(&reason), result.as_ref().ok())?;
        return Err(reason);
    }
    record(
        if result.is_ok() { "passed" } else { "refused" },
        result.as_ref().err(),
        result.as_ref().ok(),
    )?;
    result.map(|_| ())
}

/// Only the lock holder visits stale test directories. An interrupted
/// updater is never credited with the time before its interruption.
fn clean_interrupted(dir: &Path) -> Outcome<()> {
    for entry in fs::read_dir(dir).map_err(why)? {
        let entry = entry.map_err(why)?;
        if !entry.file_type().map_err(why)?.is_dir()
            || !entry
                .file_name()
                .as_encoded_bytes()
                .starts_with(b"peer-trial-")
        {
            continue;
        }
        for side in ["before", "candidate"] {
            let root = entry.path().join(side);
            if !arks_for(&root.join("berth.json")).is_empty() || live_orphan(&root)?.is_some() {
                return Err(
                    "a previous trial is still running; refusing an overlapping trial".into(),
                );
            }
        }
        fs::remove_dir_all(entry.path()).map_err(why)?;
    }
    Ok(())
}

struct Side {
    root: PathBuf,
    key: DeviceKey,
    node: String,
    socket: UdpSocket,
}

impl Side {
    fn new(root: PathBuf) -> Outcome<Self> {
        create_private_dir(&root)?;
        crate::device_key::check_override_path(&root.join("key/ed25519.seed")).map_err(why)?;
        let key = DeviceKey::load_or_generate(&root.join("key/ed25519.seed")).map_err(why)?;
        let node = PeerKey::load_or_generate(&root.join("epr/peer"))
            .map_err(why)?
            .node_id()
            .to_string();
        let socket = UdpSocket::bind("127.0.0.1:0").map_err(why)?;
        Ok(Self {
            root,
            key,
            node,
            socket,
        })
    }

    fn addr(&self) -> Outcome<String> {
        Ok(format!(
            "{}@{}",
            self.node,
            self.socket.local_addr().map_err(why)?
        ))
    }

    fn prepare(&self, other: &Self) -> Outcome<()> {
        let roster = SidecarRoster::open(&self.root, HANDLE).map_err(why)?;
        let did = self.key.did_key();
        let mut genesis = ParticipantRow::Genesis {
            handle: HANDLE.into(),
            chain_root: did.clone(),
            signer: did,
            record_cid: atom_cid(&self.node).map_err(why)?.to_string(),
            signature: String::new(),
        };
        let signed =
            eprfs_meta::hex_lower(&self.key.sign(&genesis.signing_message().map_err(why)?));
        if let ParticipantRow::Genesis { signature, .. } = &mut genesis {
            *signature = signed;
        }
        roster.append(genesis).map_err(why)?;
        let request = actor::device_enroll(&self.root, HANDLE, &other.key).map_err(why)?;
        let auth = actor::device_authorize(
            &self.root,
            &serde_json::to_string(&request).map_err(why)?,
            &self.key,
        )
        .map_err(why)?;
        actor::device_bind(
            &self.root,
            &serde_json::to_string(&auth).map_err(why)?,
            &other.key,
        )
        .map_err(why)?;
        for side in [self, other] {
            actor::device_endpoint(&self.root, Some(HANDLE), &side.node, &side.key).map_err(why)?;
            fs::write(
                side.root.join("policy.json"),
                br#"{"berth":{"channel":{"crosses":{"dev-berth-events@1":["claim","release"]}}}}"#,
            )
            .map_err(why)?;
        }
        let copy = SidecarRoster::open(&other.root, HANDLE).map_err(why)?;
        create_private_dir(&other.root.join(".eprfs/status/participants"))?;
        fs::copy(roster.log_path(), copy.log_path()).map_err(why)?;
        Ok(())
    }
}

impl Side {
    fn start(self, ark: &Path, path: &Path, other: &str) -> Outcome<Running> {
        let root = self.root;
        let executable = path.canonicalize().map_err(why)?;
        let digest = ark_supervisor::sha256_file(&executable).map_err(why)?;
        let addr = self.socket.local_addr().map_err(why)?;
        let mut spec = ChildSpec {
            name: PEER.into(),
            artifact: ArtifactRef::Pinned {
                cid: None,
                sha256: digest,
                bytes: None,
            },
            argv: vec![
                "{artifact}".into(),
                "peer".into(),
                "serve".into(),
                "--listen".into(),
                addr.to_string(),
                "--peer".into(),
                other.into(),
                "--policy".into(),
                root.join("policy.json").display().to_string(),
            ],
            readiness: vec![
                Probe::StdoutLine {
                    contains: crate::peer::SERVING_LINE.into(),
                    patience_ms: 30_000,
                },
                Probe::ExecutableIdentity {
                    patience_ms: 60_000,
                },
            ],
            ..Default::default()
        };
        spec.policy.restart = Restart::Temporary;
        for (name, path) in [
            ("EPR_BIN", executable.clone()),
            (
                crate::device_key::DEVICE_KEY_ENV,
                self.key.path().to_owned(),
            ),
            ("XDG_CONFIG_HOME", root.clone()),
            ("XDG_CACHE_HOME", root.join("cache")),
            ("EPR_STORE", root.join("bin")),
            ("EPR_PAYLOAD_STORE", root.join("payload")),
        ] {
            spec.env.insert(
                name.into(),
                path.to_str().ok_or("trial requires UTF-8 paths")?.into(),
            );
        }
        // A trial must never start a second update.
        spec.env.insert("EPR_PEER_RELAYS".into(), "off".into());
        spec.env.insert("EPR_UPDATES_EVERY_S".into(), "3600".into());
        let manifest = RuntimeManifest {
            processes: vec![spec],
            ..Default::default()
        };
        let berth = Berth {
            manifest: manifest.cid().map_err(why)?,
            data_root: root.clone(),
            artifacts: [(PEER.into(), executable)].into(),
            ..Default::default()
        };
        write_atomic(
            &root.join("manifest.json"),
            &serde_json::to_vec(&manifest).map_err(why)?,
        )?;
        write_atomic(
            &root.join("berth.json"),
            &serde_json::to_vec(&berth).map_err(why)?,
        )?;
        let log = fs::File::create(root.join("ark.log")).map_err(why)?;
        let mut command = Command::new(ark);
        command
            .env_clear()
            .current_dir(&root)
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &root)
            .arg("run")
            .arg("--manifest")
            .arg(root.join("manifest.json"))
            .arg("--berth")
            .arg(root.join("berth.json"))
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(why)?)
            .stderr(log);
        let owner = std::process::id();
        // SAFETY: only nonallocating Linux syscalls run between fork and exec.
        // Termination reaches trial Ark even if its updater dies mid-window.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(
                    libc::PR_SET_PDEATHSIG,
                    libc::SIGTERM as libc::c_ulong,
                    0,
                    0,
                    0,
                ) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::getppid() as u32 != owner {
                    return Err(std::io::Error::from_raw_os_error(libc::ECHILD));
                }
                Ok(())
            });
        }
        drop(self.socket);
        let child = command.spawn().map_err(why)?;
        Ok(Running {
            root,
            child,
            peer: None,
            ready: false,
            manifest: berth.manifest,
        })
    }
}

struct Running {
    root: PathBuf,
    child: Child,
    peer: Option<(u32, u64)>,
    ready: bool,
    manifest: String,
}

impl Running {
    fn owned(&self, pid: u32) -> Option<(u32, u64)> {
        let ticks = recordable_ticks(pid).ok()?;
        (proc_ppid(pid) == Some(self.child.id())).then_some((pid, ticks))
    }

    fn progress(&mut self, other: &str) -> Outcome<Option<u64>> {
        if let Some(status) = self.child.try_wait().map_err(why)? {
            return Err(format!(
                "trial Ark exited {status}: {}",
                tail(&self.root.join("ark.log"), 3)
            ));
        }
        let process = load_passport(&self.root)?
            .filter(|p| p.manifest == self.manifest)
            .and_then(|p| p.processes.into_iter().find(|p| p.name == PEER));
        if process
            .as_ref()
            .is_some_and(|p| p.deaths_in_window > 0 || p.shed.is_some())
        {
            return Err("the trial peer died or was shed".into());
        }
        // Own the child as soon as it spawns, including during the potentially
        // slow executable identity probe. Never accept a replacement.
        self.ready = process.as_ref().is_some_and(|p| p.ready);
        let peer = process.and_then(|p| self.owned(p.pid?));
        if self.peer.is_some() && self.peer != peer {
            return Err("the trial peer died or was restarted".into());
        }
        self.peer = peer;
        if !self.ready || peer.is_none() {
            return Ok(None);
        }
        let table = HeadTable::load(&self.root.join("epr/peer")).map_err(why)?;
        Ok(table.devices.get(other).map(|device| device.seq))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // The owned Child remains unreaped while signalling. A PID which
        // left the passport is never signalled by number alone.
        if matches!(self.child.try_wait(), Ok(None)) {
            if let Ok(ticks) = recordable_ticks(self.child.id()) {
                let _ = signal_same(self.child.id(), ticks, libc::SIGTERM);
            }
            let until = Instant::now() + Duration::from_secs(10);
            while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < until {
                // The other side can refuse while Ark is still resolving
                // this executable. Catch a spawn during shutdown as well.
                if self.peer.is_none() {
                    self.peer = load_passport(&self.root)
                        .ok()
                        .flatten()
                        .filter(|p| p.manifest == self.manifest)
                        .and_then(|p| p.processes.into_iter().find(|p| p.name == PEER))
                        .and_then(|p| self.owned(p.pid?));
                }
                thread::sleep(Duration::from_millis(50));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some((pid, ticks)) = self.peer {
            let _ = signal_same(pid, ticks, libc::SIGKILL);
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Exchange {
    first_heads: (u64, u64),
    final_heads: (u64, u64),
    observed_ms: u128,
}

fn exercise(
    dir: &Path,
    ark: &Path,
    before: &Path,
    candidate: &Path,
    window: Duration,
    monitor: impl Fn() -> Outcome<()>,
) -> Outcome<Exchange> {
    let home = tempfile::Builder::new()
        .prefix("peer-trial-")
        .tempdir_in(dir)
        .map_err(why)?;
    let a = Side::new(home.path().join("before"))?;
    let b = Side::new(home.path().join("candidate"))?;
    a.prepare(&b)?;
    let did_a = a.key.did_key();
    let did_b = b.key.did_key();
    let addr_a = a.addr()?;
    let mut previous = a.start(ark, before, &b.addr()?)?;
    let mut trial = b.start(ark, candidate, &addr_a)?;
    let start = Instant::now();
    let mut watch = watch::Watch::default();
    let mut first = None;
    loop {
        monitor()?;
        let progress = previous.progress(&did_b)?.zip(trial.progress(&did_a)?);
        let elapsed = start.elapsed();
        if elapsed > watch::STARTUP + window + watch::STALE {
            return Err("peer trial timed out waiting for reciprocal folds".into());
        }
        if let Some(pair) = progress {
            first.get_or_insert((pair, elapsed));
        }
        if watch.observe(elapsed, progress, window).map_err(|why| {
            format!(
                "{why} (before ready={}, candidate ready={}, reciprocal={})",
                previous.ready,
                trial.ready,
                progress.is_some()
            )
        })? {
            let (first_heads, at) = first.ok_or("missing initial exchange")?;
            return Ok(Exchange {
                first_heads,
                final_heads: progress.ok_or("missing final exchange")?,
                observed_ms: elapsed.saturating_sub(at).as_millis(),
            });
        }
        thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_ark_is_distinct_from_a_broken_passport() {
        let root = tempfile::tempdir().unwrap();
        assert!(!peer_trial_available(root.path()));
        let dir = default_data_root(root.path());
        create_private_dir(&dir).unwrap();
        fs::write(dir.join("supervise.json"), "{").unwrap();
        assert!(peer_trial_available(root.path()));
    }

    #[test]
    fn cannot_confirm_a_missing_service_or_a_set_aside_release() {
        let dir = tempfile::tempdir().unwrap();
        assert!(verify_trial_service(dir.path(), ARK_TOOL, Path::new("/bin/false")).is_err());
        let mut ark = Started {
            set_aside: Some(SetAside {
                release: "failed".into(),
                failed: None,
            }),
            ..Default::default()
        };
        assert!(!settled(&ark, Some("failed")));
        assert!(settled(&ark, Some("previous")));
        assert!(settled(&ark, None));
        ark.asked_to_stop = Some(Asked {
            pid: ark.pid,
            start_ticks: ark.start_ticks,
        });
        assert!(!settled(&ark, None));
    }

    #[test]
    fn an_early_timer_waits_for_the_restart_receipt_but_not_forever() {
        let mut row = receipt::Row::new("arrival", None, None);
        let at = row.at.parse::<chrono::DateTime<chrono::Utc>>().unwrap();
        row.outcome = "carried".into();
        assert!(awaiting_restart(&row, at + Duration::from_secs(65)));
        assert!(!awaiting_restart(&row, at + DEFERRED_WAIT));
        for outcome in ["not-ready", "ready", "fell-back"] {
            row.outcome = outcome.into();
            assert!(!awaiting_restart(&row, at));
        }
    }

    #[test]
    fn restart_must_be_for_this_asker_and_no_operator_stop_can_be_undone() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        let data = default_data_root(root);
        create_private_dir(&data).unwrap();
        assert!(!trial_restart_enabled(root));
        assert!(!trial_carried(root));
        receipt::Row::new("arrival", None, None).record(
            &data,
            "carried",
            Some("foreign.service".into()),
            0,
        );
        assert!(!trial_carried(root));
        let unit = carry_unit_name(Some(recordable_ticks(std::process::id()).unwrap())).unwrap();
        receipt::Row::new("arrival", None, None).record(
            &data,
            "carried",
            Some(format!("{unit}.service")),
            0,
        );
        assert!(trial_carried(root));
    }

    #[test]
    fn clean_only_stopped_trials_preserving_receipts() {
        let dir = tempfile::tempdir().unwrap();
        let stopped = dir.path().join("peer-trial-interrupted");
        create_private_dir(&stopped.join("before")).unwrap();
        fs::write(dir.path().join("last.json"), "observing").unwrap();
        clean_interrupted(dir.path()).unwrap();
        assert!(dir.path().join("last.json").exists());
        assert!(!stopped.exists());
    }

    #[test]
    fn trial_enrollment_creates_two_separate_stores() {
        let dir = tempfile::tempdir().unwrap();
        let a = Side::new(dir.path().join("a")).unwrap();
        let b = Side::new(dir.path().join("b")).unwrap();
        a.prepare(&b).unwrap();
        assert_ne!(a.key.did_key(), b.key.did_key());
        assert_ne!(a.node, b.node);
        assert_ne!(a.addr().unwrap(), b.addr().unwrap());
        for side in [&a, &b] {
            assert_eq!(
                SidecarRoster::open(&side.root, HANDLE)
                    .unwrap()
                    .read()
                    .unwrap()
                    .rows()
                    .len(),
                4
            );
        }
    }

    #[test]
    #[ignore = "needs built ARK_BIN and EPR_TRIAL_BIN, with loopback UDP available"]
    fn live_trial() {
        let dir = tempfile::tempdir().unwrap();
        let ark = PathBuf::from(std::env::var_os("ARK_BIN").unwrap());
        let epr = PathBuf::from(std::env::var_os("EPR_TRIAL_BIN").unwrap());
        let candidate = std::env::var_os("EPR_TRIAL_CANDIDATE")
            .map(PathBuf::from)
            .unwrap_or_else(|| epr.clone());
        // Keep an independent old installation serving, with its own sibling.
        // The same two processes must still exchange after both refusals.
        let device = tempfile::tempdir().unwrap();
        // A concurrent build can replace either input during the long trial.
        let snapshot = |source: &Path, name: &str| {
            let target = device.path().join(name);
            fs::copy(source, &target).unwrap();
            eprintln!(
                "{name} sha256={}",
                ark_supervisor::sha256_file(&target).unwrap()
            );
            target
        };
        let epr = snapshot(&epr, "previous-epr");
        let candidate = snapshot(&candidate, "candidate-epr");
        let installed = Side::new(device.path().join("installed")).unwrap();
        let sibling = Side::new(device.path().join("sibling")).unwrap();
        installed.prepare(&sibling).unwrap();
        let (old, other) = (installed.key.did_key(), sibling.key.did_key());
        let addr = installed.addr().unwrap();
        let mut serving = installed
            .start(&ark, &epr, &sibling.addr().unwrap())
            .unwrap();
        let mut observer = sibling.start(&ark, &epr, &addr).unwrap();
        let wait = Instant::now();
        let first = loop {
            if let Some(pair) = serving
                .progress(&other)
                .unwrap()
                .zip(observer.progress(&old).unwrap())
            {
                break pair;
            }
            assert!(wait.elapsed() < watch::STARTUP);
            thread::sleep(Duration::from_millis(250));
        };
        let service = serving.peer.unwrap();
        let supervisor = serving.child.id();
        let monitor = || {
            assert_eq!(proc_ppid(service.0), Some(supervisor));
            assert!(is_same_process(service.0, service.1));
            Ok(())
        };
        let good = exercise(dir.path(), &ark, &epr, &candidate, WINDOW, monitor);
        let proof = good.unwrap();
        eprintln!("good trial: {proof:?}");
        assert!(proof.observed_ms >= WINDOW.as_millis());
        assert!(
            proof.first_heads.0 < proof.final_heads.0 && proof.first_heads.1 < proof.final_heads.1
        );
        let interrupted = std::cell::Cell::new(false);
        let late = exercise(dir.path(), &ark, &epr, &candidate, WINDOW, || {
            monitor()?;
            if interrupted.get() {
                return Ok(());
            }
            let root = fs::read_dir(dir.path())
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path()
                .join("candidate");
            if let Some(passport) = load_passport(&root)? {
                if let Some(pid) = passport
                    .processes
                    .iter()
                    .find(|p| p.ready)
                    .and_then(|p| p.pid)
                {
                    let ticks = recordable_ticks(pid)?;
                    assert_eq!(fs::read_link(format!("/proc/{pid}/cwd")).unwrap(), root);
                    signal_same(pid, ticks, libc::SIGTERM)?;
                    interrupted.set(true);
                }
            }
            Ok(())
        });
        eprintln!("death after readiness: {late:?}");
        assert!(interrupted.get() && late.is_err(), "{late:?}");
        let bad = exercise(
            dir.path(),
            &ark,
            &epr,
            Path::new("/bin/false"),
            WINDOW,
            monitor,
        );
        eprintln!("failed start: {bad:?}");
        assert!(bad.is_err());
        monitor().unwrap();
        let mut heads = || {
            serving
                .progress(&other)
                .unwrap()
                .zip(observer.progress(&old).unwrap())
                .unwrap()
        };
        let after = heads();
        assert!(after.0 > first.0 && after.1 > first.1);
        let wait = Instant::now();
        let last = loop {
            monitor().unwrap();
            let pair = heads();
            if pair.0 > after.0 && pair.1 > after.1 {
                break pair;
            }
            assert!(wait.elapsed() < watch::STALE);
            thread::sleep(Duration::from_millis(250));
        };
        assert_eq!(serving.peer, Some(service));
        eprintln!("same previous peer {service:?} under Ark {supervisor}: {first:?} -> {after:?} after refusal -> {last:?}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
