//! Select only already published bytes. A failed attempt never falls back to a build.
use super::*;
use crate::device::{declaration, supervise};
use elohim_device_runtime::bin_store::{PeerServing, Transition};

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn declared(tool: &str, permitted_pin: Option<&str>) -> Result<String, String> {
    let head = declaration::store(None, None, None)?
        .read()
        .map_err(message)?;
    let follow = head
        .follows
        .iter()
        .find(|f| f.channel == format!("bin:{tool}"))
        .ok_or("no longer followed")?;
    if !follow.mode.applies() || follow.pin.as_deref() != permitted_pin {
        return Err("observe mode or a pin prevents a trial".into());
    }
    if !crate::bin::declares_peer_serve(&head, "epr") {
        return Err("no supervised peer".into());
    }
    head.cid().map_err(message)
}

/// Session arrival must never convert refusal by a capable supervisor into a legacy follow.
pub(crate) fn arrival(store: Store, root: &Path, pin: Option<&str>) -> Result<Store, String> {
    if store.tool() != "epr"
        || !supervise::peer_trial_available(root)
        || !store.root().join("current.json").exists()
    {
        return Ok(store);
    }
    let manifest = declared("epr", pin)?;
    let pin = pin.map(str::to_owned);
    let root = root.to_owned();
    Ok(store.with_landing_trial(move |old, new, path| {
        if pin.as_deref().is_some_and(|required| required != new) {
            return Err("candidate does not match the declared pin".into());
        }
        supervise::trial_peer(&root, old, new, path)?;
        if declared("epr", pin.as_deref())? != manifest {
            return Err("follow declaration moved during trial".into());
        }
        Ok(())
    }))
}

fn enabled() -> bool {
    std::env::var("EPR_UPDATES_TRIAL").as_deref() == Ok("1")
}

fn quiet(status: &serde_json::Value) -> bool {
    status
        .get("unavailable")
        .is_some_and(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty) || v == false)
        && status["moorings"]
            .as_array()
            .is_some_and(|sessions| sessions.iter().all(|s| s["presence"]["state"] == "idle"))
}

fn quiet_device(root: &Path) -> Result<(), String> {
    let program = std::env::var_os("EPR_BERTH_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("genesis/agentic/bin/berth"));
    let result = SystemRunner
        .run(&CommandSpec {
            program: program.to_string_lossy().into_owned(),
            args: vec!["status".into(), "--json".into()],
            cwd: Some(root.to_owned()),
            env: BTreeMap::new(),
            timeout: Duration::from_secs(30),
            running_clock: None,
        })
        .map_err(message)?;
    if !result.success || !quiet(&serde_json::from_str(&result.stdout).map_err(message)?) {
        return Err("device activity or incomplete Berth status".into());
    }
    Ok(())
}

fn checked_offer(root: &Path, name: &str, build: &Build) -> Result<Offer, String> {
    let published = crate::device::published_refs()
        .into_iter()
        .next()
        .ok_or("no published branch")?;
    let reference = fetch_published(root, &published)?;
    if !rev_list(root, &[&reference])?.contains(&build.commit) {
        return Err("candidate is no longer published".into());
    }
    let found = crate::peer::custody_artifacts(root, None).map_err(message)?;
    let rosters = Rosters::read(root, &reference, &found.served_root)?;
    let bins = Registry::discover()
        .and_then(|r| r.tool(name))
        .map_err(message)?
        .bins;
    let offer = sibling::offers(&found.rows, &found.device, &build.commit, &bins)
        .into_iter()
        .find(|o| {
            o.release == build.release
                && build.device.as_ref() == Some(&o.device)
                && rosters.published.admits_device(&o.device)
        })
        .ok_or("candidate lost its admitted provider")?;
    sibling::on_this_device(root, name, |judges| {
        sibling::admissible(&offer, judges.payload_format, judges.admit)
    })??;
    Ok(offer)
}

// Use a detached checkout for source selection. The real device checkout still answers
// the health probes. Never switch a person's checkout or move origin/dev here.
fn at_commit<T>(
    root: &Path,
    commit: &str,
    act: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid commit".into());
    }
    let home = arrival_work::worker_dir().map_err(message)?;
    let temp = tempfile::Builder::new()
        .prefix("select-")
        .tempdir_in(home)
        .map_err(message)?;
    let path = temp.path().join("checkout");
    let dir = path.to_str().ok_or("non UTF-8 checkout")?;
    git(
        root,
        &["worktree", "add", "--detach", "--quiet", dir, commit],
    )?;
    let outcome = act(&path);
    if let Err(error) = git(root, &["worktree", "remove", dir]) {
        say_on_stderr(&format!(
            "device updates: {error}, retained {}",
            temp.keep().display()
        ));
    }
    outcome
}

fn serving(root: &Path, name: &str, store: &Store, expected: &str) -> Result<(), String> {
    let (current, program) = store.current_artifact().map_err(message)?;
    if current != expected {
        return Err("installed release changed".into());
    }
    let (ok, why, _) = supervise::check(root, false);
    if !ok || supervise::child_behind(root) {
        return Err(format!("supervisor did not converge: {why}"));
    }
    supervise::verify_trial_service(root, name, &program)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Receipt {
    pub(super) at: DateTime<Utc>,
    before: String,
    candidate: String,
    failures: u32,
    pub(super) detail: String,
}

impl Receipt {
    fn waits(&self, before: &Build, candidate: &Build, now: DateTime<Utc>) -> bool {
        self.failures > 0
            && self.before == before.release
            && self.candidate == candidate.release
            && now >= self.at
            && now
                .signed_duration_since(self.at)
                .to_std()
                .is_ok_and(|age| age < wait_after(self.failures))
    }
}

#[derive(Serialize, Deserialize)]
struct Pending {
    name: String,
    before: Build,
    candidate: Build,
}

impl Pending {
    fn recover(&self, root: &Path, store: &Store) -> Result<Option<String>, String> {
        let (current, _) = store.current_artifact().map_err(message)?;
        if current == self.candidate.release {
            at_commit(root, &self.before.commit, |selection| {
                store
                    .clone()
                    .with_health_root(selection, root)
                    .map_err(message)?
                    .land_expected(
                        &self.before.release,
                        &self.before.commit,
                        selection,
                        Transition::Revert,
                        Some(&current),
                    )
                    .map_err(message)?;
                Ok(())
            })?;
        } else if current != self.before.release {
            // A concurrent installer owns this head. Retire the old journal
            // only after the winning release is verified in service.
            serving(root, &self.name, store, &current)?;
            return Ok(Some(format!("another landing won, {current} is serving")));
        }
        if serving(root, &self.name, store, &self.before.release).is_err() {
            if !supervise::trial_restart_enabled(root) {
                return Err("automatic restart unavailable or stopped".into());
            }
            supervise::after_landing(root)?;
            if supervise::trial_carried(root) {
                return Ok(None);
            }
        }
        serving(root, &self.name, store, &self.before.release)?;
        Ok(Some(format!(
            "previous {} serving after refusal of {}",
            self.before.release, self.candidate.release
        )))
    }

    fn apply(&self, root: &Path, store: &Store) -> Result<Option<String>, String> {
        let name = &self.name;
        let build = &self.candidate;
        let manifest = declared(name, None)?;
        serving(root, name, store, &self.before.release)?;
        quiet_device(root)?;
        let offer = checked_offer(root, name, build)?;
        let kept = sibling::not_run_dir(name)?;
        if !sibling::is_kept(&kept, &offer) {
            return Err("no complete verified private copy".into());
        }
        at_commit(root, &build.commit, |selection| {
            // Custody cites the publication commit. Ingest and land at the last
            // change to this tool, as an ordinary follow of that checkout does.
            let source = store.source_state(selection).map_err(message)?;
            let commit = source["head"].as_str().ok_or("missing source commit")?;
            if source["clean"] != true || !store.built_from(selection, &build.commit, commit) {
                return Err("selection does not reproduce the offered source".into());
            }
            let incoming = incoming()?;
            sibling::on_this_device(root, name, |j| {
                let local = |output: &str, dest: &Path| {
                    sibling::from_kept(&kept, output, dest)
                        .then_some(())
                        .ok_or_else(|| "kept bytes changed".to_string())
                };
                let judges = Judges {
                    payload_format: j.payload_format,
                    admit: j.admit,
                    fetch: &local,
                    staged: j.staged,
                };
                sibling::draw_first(
                    store,
                    selection,
                    commit,
                    &incoming,
                    std::slice::from_ref(&offer),
                    &judges,
                )
                .map_err(|e| match e {
                    sibling::Draw::Gap(why) => why,
                    sibling::Draw::Refused(r) => r.to_string(),
                })
            })??;
            let checkout = root.to_owned();
            let candidate = build.clone();
            let tool = name.clone();
            let selected = store.clone().with_landing_trial(move |before, next, path| {
                if tool == "epr" {
                    supervise::trial_peer(&checkout, before, next, path)?;
                }
                if !supervise::trial_restart_enabled(&checkout)
                    || manifest != declared(&tool, None)?
                    || offer != checked_offer(&checkout, &tool, &candidate)?
                {
                    return Err("release policy or admission changed during trial".into());
                }
                quiet_device(&checkout)
            });
            selected
                .with_health_root(selection, root)
                .map_err(message)?
                .land_expected(
                    &build.release,
                    commit,
                    selection,
                    Transition::Forward,
                    Some(&self.before.release),
                )
                .map_err(message)?;
            Ok(())
        })?;
        supervise::after_landing(root)?;
        if supervise::trial_carried(root) {
            return Ok(None);
        }
        serving(root, name, store, &build.release)?;
        Ok(Some(format!(
            "promoted {} from {}",
            build.release, self.before.release
        )))
    }
}

/// The updater fetches a declared remote into a private tracking ref. Require
/// that exact mirror for publication even if a local branch has moved ahead.
fn select_mirror(registry: &mut Registry, name: &str) -> Result<(), String> {
    let published = crate::device::arrival::published_refs(Some(registry))
        .into_iter()
        .next()
        .ok_or("no published remote")?;
    let branch = published
        .strip_prefix("refs/remotes/")
        .ok_or("not a remote")?;
    let tool = registry.tools.get_mut(name).ok_or("tool missing")?;
    let refs = tool["source"]["publishedRef"]
        .as_array_mut()
        .ok_or("no declared publications")?;
    if !refs.iter().any(|r| r.as_str() == Some(published.as_str())) {
        return Err("tool does not follow the fetched remote".into());
    }
    *refs = vec![serde_json::Value::String(format!("{FETCHED_REFS}{branch}"))];
    Ok(())
}

/// A request can lose its parent as the old peer stops. Only one worker owns
/// this journal. On the next look settle the exact attempted pair before any new move.
pub(super) fn finish(
    root: &Path,
    dir: &Path,
    record: &mut Record,
    until: Instant,
) -> Result<(), String> {
    let journal = dir.join(JOURNAL);
    let old = match fs::read(&journal) {
        Ok(bytes) => Some(serde_json::from_slice::<Pending>(&bytes).map_err(message)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(message(e)),
    };
    if old.is_none() && !enabled() {
        return Ok(());
    }
    let recovering = old.is_some();
    let choice = old.or_else(|| {
        ["epr", "ark"].into_iter().find_map(|name| {
            let tool = record.tools.get(name)?;
            let candidate = tool.fetched.clone()?;
            let before = tool.installed.clone()?;
            if record
                .trials
                .get(name)
                .is_some_and(|last| last.waits(&before, &candidate, Utc::now()))
            {
                return None;
            }
            (tool.outcome == Outcome::Fetched && candidate.device.is_some()).then_some(Pending {
                before,
                candidate,
                name: name.into(),
            })
        })
    });
    let Some(attempt) = choice else { return Ok(()) };
    let name = &attempt.name;
    if !matches!(name.as_str(), "epr" | "ark") {
        return Err("unsupported pending tool".into());
    }
    let tell = |record: &mut Record, detail: String| {
        say_on_stderr(&format!("device updates {name}: {detail}"));
        if let Some(tool) = record.tools.get_mut(name) {
            tool.trial = Some(detail);
        }
        write(dir, record)
    };
    let Some(_lock) = arrival_work::try_lock(dir, arrival_work::WORKER_LOCK).map_err(message)?
    else {
        return tell(record, "deferred while arrival is installing".into());
    };
    if !supervise::trial_restart_enabled(root) {
        return tell(
            record,
            "deferred because supervised restarts are unavailable, disabled or already in progress"
                .into(),
        );
    }
    if !recovering && until.saturating_duration_since(Instant::now()) < Duration::from_secs(360) {
        return tell(
            record,
            "deferred because there is too little time for a supervised trial".into(),
        );
    }
    let mut registry = Registry::discover().map_err(message)?;
    select_mirror(&mut registry, name)?;
    let store = open(&registry, name)?
        .with_runner(std::sync::Arc::new(crate::git::DeviceRunner))
        .with_peer_serving(PeerServing::Required);
    if !recovering {
        if let Err(why) =
            quiet_device(root).and_then(|()| serving(root, name, &store, &attempt.before.release))
        {
            return tell(record, format!("deferred: {why}"));
        }
        tell(
            record,
            format!(
                "trying {} with {} retained",
                attempt.candidate.release, attempt.before.release
            ),
        )?;
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(message)?;
        serde_json::to_writer(&mut file, &attempt).map_err(message)?;
        file.as_file().sync_all().map_err(message)?;
        file.persist_noclobber(&journal).map_err(message)?;
        fs::File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(message)?;
    }
    let result = if recovering {
        serving(root, name, &store, &attempt.candidate.release)
            .map(|()| format!("confirmed {} after restart", attempt.candidate.release))
    } else {
        match attempt.apply(root, &store) {
            Ok(Some(detail)) => Ok(detail),
            Ok(None) => {
                return tell(
                    record,
                    format!(
                        "supervisor handover pending for {}",
                        attempt.candidate.release
                    ),
                )
            }
            Err(reason) => Err(reason),
        }
    };
    let (detail, failures) = match result {
        Ok(detail) => (detail, 0),
        Err(reason) => match attempt.recover(root, &store) {
            Ok(None) => {
                return tell(
                    record,
                    format!("refused: {reason}, recovery handover pending"),
                )
            }
            Ok(Some(recovered)) => {
                let previous = record
                    .trials
                    .get(name)
                    .filter(|last| {
                        last.before == attempt.before.release
                            && last.candidate == attempt.candidate.release
                    })
                    .map_or(0, |last| last.failures);
                (
                    format!("refused: {reason}, {recovered}"),
                    previous.saturating_add(1),
                )
            }
            Err(error) => {
                let why = format!("trial failed: {reason}, recovery failed: {error}");
                tell(record, why.clone())?;
                return Err(why);
            }
        },
    };
    record.trials.insert(
        name.clone(),
        Receipt {
            at: Utc::now(),
            before: attempt.before.release,
            candidate: attempt.candidate.release,
            failures,
            detail: detail.clone(),
        },
    );
    tell(record, detail)?;
    fs::remove_file(&journal).map_err(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn selection_uses_only_the_tools_declared_remote_and_its_private_mirror() {
        let mut registry: Registry = serde_json::from_value(json!({
            "version":1, "tools":{
                "epr":{"bins":["epr"],"source":{"publishedRef":["refs/heads/dev","refs/remotes/origin/dev"]}},
                "ark":{"bins":["ark"],"source":{"publishedRef":["refs/remotes/another/dev"]}}
            }
        })).unwrap();
        assert!(select_mirror(&mut registry, "ark").is_err());
        select_mirror(&mut registry, "epr").unwrap();
        assert_eq!(
            registry.tools["epr"]["source"]["publishedRef"],
            json!(["refs/eprfs/updates/origin/dev"])
        );
    }

    #[test]
    fn failed_trials_wait_only_for_the_same_pair() {
        let build = |release: &str| Build {
            release: release.into(),
            commit: "abc".into(),
            device: None,
        };
        let at = Utc::now();
        let last = Receipt {
            at,
            before: "old".into(),
            candidate: "bad".into(),
            failures: 2,
            detail: "refused".into(),
        };
        assert!(last.waits(&build("old"), &build("bad"), at + EVERY));
        assert!(!last.waits(&build("old"), &build("new"), at));
        assert!(!last.waits(&build("old"), &build("bad"), at + EVERY * 2));
        assert!(!last.waits(&build("old"), &build("bad"), at - EVERY));
    }

    #[test]
    fn a_busy_or_unreadable_device_cannot_change_its_supervisor() {
        assert!(quiet(&json!({"moorings":[],"unavailable":[]})));
        assert!(!quiet(
            &json!({"moorings":[{"presence":{"state":"working"}}],"unavailable":[]})
        ));
        assert!(!quiet(
            &json!({"moorings":[],"unavailable":[{"source":"local"}]})
        ));
        assert!(!quiet(&json!({})));
    }
}
