//! Thin command adapter for the device-runtime library.
use elohim_device_runtime::{
    bin_store::{
        self, FollowBuild, IngestOptions, PeerServing, Refusal, Registry, Release, Store,
        Transition,
    },
    manifest_store::ManifestStore,
    session,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

fn argument(detail: impl Into<String>) -> Refusal {
    Refusal {
        kind: "arguments".into(),
        detail: detail.into(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LocalBuildRole {
    Builder,
    Other(String),
    Unknown(String),
}

impl LocalBuildRole {
    fn may_build(&self) -> bool {
        matches!(self, Self::Builder | Self::Unknown(_))
    }

    pub(crate) fn follow_build(&self, draw_from: &str) -> FollowBuild {
        match self {
            Self::Builder => FollowBuild::builder(),
            Self::Other(role) => FollowBuild::not_builder(role, draw_from),
            Self::Unknown(_) => FollowBuild::builder(),
        }
    }

    pub(crate) fn warn_if_unknown(&self) {
        if let Self::Unknown(reason) = self {
            eprintln!(
                "warning: build-role {reason}; building as before; declare it: epr device \
                 build-role builder --until <RFC3339> | carrier | neither"
            );
        }
    }
}

/// Read the same device-local `build-role.json` that `epr device status` reports, through its own
/// reader. Missing, malformed, unsupported and expired records preserve the historical build
/// fallback and are surfaced by [`LocalBuildRole::warn_if_unknown`].
pub(crate) fn local_build_role() -> LocalBuildRole {
    match elohim_device_runtime::layout::resolve()
        .and_then(|layout| layout.config_dir().map(Path::to_owned))
    {
        Ok(config_dir) => build_role_in(&config_dir),
        Err(error) => LocalBuildRole::Unknown(format!("unreadable: {error}")),
    }
}

/// The role read from `build-role.json` in `config_dir`, and nothing else there: the device's
/// offer (`device-offer.json`) never changes whether this device builds.
fn build_role_in(config_dir: &Path) -> LocalBuildRole {
    let path = crate::device::build_role_path(config_dir);
    match std::fs::read(&path) {
        Ok(bytes) => build_role_from_bytes(&bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            LocalBuildRole::Unknown("missing".into())
        }
        Err(error) => LocalBuildRole::Unknown(format!("unreadable: {}: {error}", path.display())),
    }
}

fn build_role_from_bytes(bytes: &[u8]) -> LocalBuildRole {
    use crate::device::BuildRole;
    match crate::device::follow_build_role(bytes) {
        Ok(BuildRole::Builder) => LocalBuildRole::Builder,
        Ok(BuildRole::Carrier) => LocalBuildRole::Other("carrier".into()),
        Ok(BuildRole::Neither) => LocalBuildRole::Other("neither".into()),
        Err(reason) => LocalBuildRole::Unknown(reason),
    }
}

#[cfg(feature = "peer")]
fn payload_formats_admit(
    formats: &[crate::payload::PayloadFormat],
    device_format: crate::payload::PayloadFormat,
) -> Result<(), String> {
    if formats.contains(&device_format) {
        return Ok(());
    }
    Err(format!(
        "refused: release opens {}; this device's payload store is {device_format}",
        formats
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

#[cfg(feature = "peer")]
pub(crate) fn payload_store_configured(store: Store, tool: &str) -> Result<Store, Refusal> {
    if tool != "epr" {
        return Ok(store);
    }
    let payload_dir =
        crate::peer::payload_store_dir(&crate::peer::Options::default()).map_err(|error| {
            Refusal {
                kind: "payload-store".into(),
                detail: error.to_string(),
            }
        })?;
    let format = crate::payload::existing_format(&payload_dir).map_err(|error| Refusal {
        kind: "payload-store".into(),
        detail: error.to_string(),
    })?;
    Ok(store.with_payload_store_format(format.map(|format| format.marker())))
}

#[cfg(not(feature = "peer"))]
pub(crate) fn payload_store_configured(store: Store, _tool: &str) -> Result<Store, Refusal> {
    Ok(store)
}

#[cfg(feature = "peer")]
fn held_payload_formats(tool: &str, stored: &Path) -> Result<Option<String>, String> {
    if tool != "epr" {
        return Ok(None);
    }
    let bytes = std::fs::read(stored)
        .map_err(|error| format!("cannot read held epr at {}: {error}", stored.display()))?;
    crate::payload::PayloadFormat::probe_supported_bytes(&bytes)
        .map(|formats| {
            formats
                .into_iter()
                .map(|format| format.marker())
                .collect::<Vec<_>>()
                .join(",")
        })
        .map(Some)
}

#[cfg(not(feature = "peer"))]
fn held_payload_formats(_tool: &str, _stored: &Path) -> Result<Option<String>, String> {
    Ok(None)
}

fn payload_formats_trace(
    tool: &str,
    release: &Release,
    store_format: Option<&str>,
) -> Option<String> {
    if tool != "epr" {
        return None;
    }
    let statement = release.extra.get("payloadFormats")?.as_str()?;
    let store_format = store_format?;
    Some(format!(
        "payload formats: {statement} ok (store: {store_format})"
    ))
}

fn label_status_derivation_keys_unverified(status: &mut Value) {
    let Some(candidates) = status.get_mut("candidates").and_then(Value::as_array_mut) else {
        return;
    };
    for candidate in candidates {
        let Some(annotations) = candidate
            .get_mut("annotations")
            .and_then(Value::as_object_mut)
        else {
            continue;
        };
        if let Some(keys) = annotations.remove("derivationKeys") {
            annotations.insert("derivationKeysUnverified".into(), keys);
        }
    }
}

fn land_transition(
    flags: &BTreeSet<&str>,
    options: &BTreeMap<&str, &str>,
    expected: &str,
) -> Result<Transition, Refusal> {
    let rebase = flags.contains("--rebase-lineage");
    let revert = flags.contains("--revert");
    if rebase && revert {
        return Err(argument(
            "--rebase-lineage and --revert are mutually exclusive",
        ));
    }
    if rebase {
        if expected == "none" {
            return Err(argument(
                "--rebase-lineage requires --expect <current-cid>, not none",
            ));
        }
        let reason = options
            .get("--reason")
            .filter(|reason| !reason.trim().is_empty())
            .ok_or_else(|| argument("--rebase-lineage requires --reason <text>"))?;
        return Ok(Transition::RebaseLineage {
            reason: (*reason).to_owned(),
        });
    }
    Ok(if revert {
        Transition::Revert
    } else {
        Transition::Forward
    })
}
/// Parse, call the device library, and render one bin command. Returns a process exit code.
pub fn run(args: &[String]) -> i32 {
    // Stdout is this verb's JSON; a restart after a landing speaks on stderr.
    crate::device::supervise::say_on_stderr();
    match execute_with(args, true, true) {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(e) => {
            let code = if e.kind == "not-a-builder" { 3 } else { 2 };
            eprintln!("{e}");
            code
        }
    }
}
/// Run one bin verb without the restart after a landing: arrival asks the device ark itself
/// (see `device::arrival_work::after_moves`).
pub(crate) fn execute(args: &[String]) -> Result<String, Refusal> {
    execute_with(args, false, false)
}

/// `restart`: a `follow` or forward `land` that moved current runs the hand command `epr device
/// supervise` for the person (row 35; see [`restart_after_landing`]).
fn execute_with(args: &[String], restart: bool, warn_role: bool) -> Result<String, Refusal> {
    let mut options = BTreeMap::new();
    let mut flags = BTreeSet::new();
    let mut positional = Vec::new();
    let mut rest = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            rest.extend(iter.cloned());
            break;
        }
        match arg.as_str() {
            "--repair"|"--json"|"--revert"|"--rebase-lineage"|"--current"|"--pin"|"--provisional"|"--carried"=>{ flags.insert(arg.as_str()); },
            "--tool"|"--registry"|"--store"|"--repo"|"--source-commit"|"--gate-run"|"--tree-clean"|"--commit"|"--expect"|"--expect-head"|"--reason"|"--invoked"|"--cid"|"--release"|"--closure"|"--launcher"|"--destination"|"--derivation-keys"|"--health-repo"|"--restart-after"|"--wait-pid"|"--wait-start"|"--asker-pid"|"--asker-start"|"--wait-seconds"|"--trigger"=>{ options.insert(arg.as_str(),iter.next().ok_or_else(|| argument(format!("{arg} needs a value")))?.as_str()); },
            "--help"|"-h"=>return Ok("epr bin <ingest|annotate|land|pin|resolve|status|gc|bootstrap|follow|shadows|source-state|launch|install-launcher|migrate> --tool <name> [--registry PATH] [--store PATH] [--json]; annotate requires --release <cid> --derivation-keys <json> --expect-head <commit> --repo <repo>; land requires --expect <cid|none> [--revert | --rebase-lineage --reason <text>]; follow takes [--health-repo <main checkout of --repo>] [--restart-after <pid>]".into()),
            _ if arg.starts_with('-')=>return Err(argument(format!("unknown flag {arg}"))),
            _=>positional.push(arg.as_str()),
        }
    }
    let verb = *positional
        .first()
        .ok_or_else(|| argument("missing bin verb"))?;
    if verb == "restart-after" {
        return restart_after(&options, flags.contains("--carried"));
    }
    if flags.contains("--carried") {
        return Err(argument("--carried is only valid with bin restart-after"));
    }
    if let Some(flag) = [
        "--wait-pid",
        "--wait-start",
        "--asker-pid",
        "--asker-start",
        "--wait-seconds",
        "--trigger",
    ]
    .into_iter()
    .find(|flag| options.contains_key(flag))
    {
        return Err(argument(format!(
            "{flag} is only valid with bin restart-after"
        )));
    }
    if verb != "follow" {
        if let Some(flag) = ["--health-repo", "--restart-after"]
            .into_iter()
            .find(|flag| options.contains_key(flag))
        {
            return Err(argument(format!("{flag} is only valid with bin follow")));
        }
    }
    let registry = if let Some(path) = options.get("--registry") {
        Registry::load(Path::new(path))?
    } else {
        Registry::discover()?
    };
    if verb == "launch" {
        bin_store::launch(
            &registry,
            Path::new(
                options
                    .get("--invoked")
                    .ok_or_else(|| argument("launch requires --invoked"))?,
            ),
            &rest,
        )?;
        return Ok(String::new());
    }
    let tool = options
        .get("--tool")
        .ok_or_else(|| argument("--tool is required"))?;
    let store = if let Some(path) = options.get("--store") {
        Store::new(path, tool, &registry)?
    } else {
        Store::from_environment(tool, &registry)?
    };
    let store = store.with_runner(std::sync::Arc::new(crate::git::DeviceRunner));
    #[cfg(feature = "peer")]
    let store = if *tool == "epr"
        && matches!(verb, "bootstrap" | "follow" | "source-state")
        && std::env::var(sibling::FOLLOW_SIBLING_ENV).as_deref() == Ok("1")
    {
        store.with_peer_first()
    } else {
        store
    };
    // Only the verbs that land read the device manifest for the landing policy.
    let store = if matches!(verb, "land" | "follow" | "bootstrap") {
        payload_store_configured(store, tool)?.with_peer_serving(peer_serving_policy(
            crate::device::declaration::store(None, None, None),
            tool,
        ))
    } else {
        store
    };
    #[cfg(feature = "peer")]
    let store =
        if !restart && !warn_role && *tool == "epr" && matches!(verb, "bootstrap" | "follow") {
            let checkout = store.repo_root(options.get("--repo").map(Path::new))?;
            crate::device::updates::trial::arrival(store, &checkout, None).map_err(argument)?
        } else {
            store
        };
    let repo = || store.repo_root(options.get("--repo").map(Path::new));
    let identity = session::resolve();
    let closure = options.get("--closure").map(Path::new);
    let value: Value = match verb {
        "ingest" => {
            if options.contains_key("--derivation-keys") {
                return Err(argument(
                    "--derivation-keys is only valid with bin annotate",
                ));
            }
            let source = closure
                .or_else(|| positional.get(1).map(Path::new))
                .ok_or_else(|| argument("ingest requires binary or --closure PATH"))?;
            let clean = options
                .get("--tree-clean")
                .map(|v| match v.to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => Ok(true),
                    "false" | "0" | "no" => Ok(false),
                    _ => Err(argument("--tree-clean expects true or false")),
                })
                .transpose()?;
            let ingest_options = IngestOptions {
                repo: options.get("--repo").map(PathBuf::from),
                source_commit: options.get("--source-commit").map(|s| s.to_string()),
                gate_run: options.get("--gate-run").map(|s| s.to_string()),
                tree_clean: clean,
                closure: closure.is_some(),
                payload_formats: None,
            };
            let release = if closure.is_some() {
                store.ingest(source, &ingest_options)
            } else {
                store.ingest_with_payload_formats(source, &ingest_options, |stored| {
                    held_payload_formats(tool, stored)
                })
            }?;
            json!(release)
        }
        "annotate" => {
            let release = options
                .get("--release")
                .ok_or_else(|| argument("annotate requires --release <cid>"))?;
            let expected_head = options
                .get("--expect-head")
                .ok_or_else(|| argument("annotate requires --expect-head <commit>"))?;
            let repo = options
                .get("--repo")
                .ok_or_else(|| argument("annotate requires --repo <repo>"))?;
            let keys = serde_json::from_str::<BTreeMap<String, String>>(
                options
                    .get("--derivation-keys")
                    .ok_or_else(|| argument("annotate requires --derivation-keys <json>"))?,
            )
            .map_err(|error| {
                argument(format!(
                    "--derivation-keys expects a JSON object of binary names to keys: {error}"
                ))
            })?;
            json!(store.annotate_derivation_keys(release, keys, expected_head, Path::new(repo))?)
        }
        "land" => {
            let expected = options
                .get("--expect")
                .copied()
                .ok_or_else(|| argument("land requires --expect <cid|none>"))?;
            let transition = land_transition(&flags, &options, expected)?;
            let cid = positional
                .get(1)
                .or_else(|| options.get("--cid"))
                .ok_or_else(|| argument("land requires cid"))?;
            judge_held(&store, cid)?;
            let repo = repo()?;
            // Only a forward landing restarts the device; a revert or a lineage rebase never.
            let restarts = restart && transition == Transition::Forward;
            let before = current_cid(&store);
            let release = store.land_expected(
                cid,
                options
                    .get("--commit")
                    .ok_or_else(|| argument("land requires --commit"))?,
                &repo,
                transition,
                (expected != "none").then_some(expected),
            )?;
            if let Some(trace) = payload_formats_trace(tool, &release, store.payload_store_format())
            {
                eprintln!("{trace}");
            }
            let mut value = json!(release);
            if restarts {
                with_restart(
                    &mut value,
                    restart_after_landing(&store, tool, "land", before, &repo),
                );
            }
            value
        }
        "pin" => {
            if let Some(cid) = options.get("--cid") {
                judge_held(&store, cid)?;
            }
            json!(store.pin(
                &identity,
                options.get("--cid").copied(),
                flags.contains("--provisional"),
                options.get("--repo").map(Path::new)
            )?)
        }
        "resolve" => {
            let result = if flags.contains("--current") {
                store.resolve_current(None)?
            } else {
                store.resolve(None, Some(&identity), &|k| std::env::var(k).ok(), false)?
            };
            if !flags.contains("--json") {
                return Ok(result.path.display().to_string());
            }
            json!(result)
        }
        "status" => {
            if flags.contains("--repair") {
                store.repair_heads()?;
            }
            let status = store.status(
                &identity,
                options.get("--commit").copied(),
                flags.contains("--pin"),
                &|k| std::env::var(k).ok(),
            )?;
            if !flags.contains("--json") {
                return Ok(format!(
                    "session: {} cid={}\nhead: {}\nstate: {}\nresolved: {}",
                    status.session.as_deref().unwrap_or("none"),
                    status.session_cid.as_deref().unwrap_or("none"),
                    status.head.as_deref().unwrap_or("none"),
                    if status.behind {
                        "behind"
                    } else {
                        &status.source
                    },
                    status
                        .resolved
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "none".into())
                ));
            }
            let mut value = json!(status);
            label_status_derivation_keys_unverified(&mut value);
            value
        }
        "gc" => store.gc(&session::proc_root(), None)?,
        "shadows" => json!(store.shadows(&std::env::var("PATH").unwrap_or_default())),
        "source-state" => store.source_state(&repo()?)?,
        "bootstrap" => {
            let repo = repo()?;
            let build_role = local_build_role();
            if warn_role {
                build_role.warn_if_unknown();
            }
            // The first arrival of a device that cannot build is the case the draw is for.
            let drawn = if closure.is_none() {
                sibling::before_landing(&store, tool, &repo, build_role.may_build(), true)?
            } else {
                sibling::Drawn::for_tool(tool)
            };
            let build = build_role.follow_build(drawn.draw_from());
            match store.bootstrap_for_build(&repo, closure, &build) {
                Ok(release) => {
                    let mut value = json!(release);
                    if let (Some(record), Some(map)) = (drawn.record, value.as_object_mut()) {
                        map.insert("sibling".into(), record);
                    }
                    value
                }
                Err(refusal) => return Err(drawn.explain(refusal)),
            }
        }
        "follow" => {
            let head = crate::device::declaration::store(None, None, None)
                .map_err(argument)?
                .read()?;
            match head
                .follows
                .iter()
                .find(|f| f.channel == format!("bin:{tool}"))
            {
                Some(follow) => {
                    let repo = repo()?;
                    // `--health-repo S`: R selects and builds, S (R's main checkout) answers
                    // whether this device can run the result.
                    let store = match options.get("--health-repo") {
                        Some(health) => store.clone().with_health_root(&repo, Path::new(health))?,
                        None => store.clone(),
                    };
                    let defer_behind = options
                        .get("--restart-after")
                        .map(|pid| {
                            pid.parse::<u32>()
                                .ok()
                                .filter(|pid| *pid > 0)
                                .ok_or_else(|| {
                                    argument(format!("--restart-after expects a pid, got {pid}"))
                                })
                        })
                        .transpose()?;
                    let before = current_cid(&store);
                    let build_role = local_build_role();
                    if warn_role {
                        build_role.warn_if_unknown();
                    }
                    // A closure the caller supplied is the bytes to follow; nothing is drawn.
                    let drawn = if follow.mode.applies() && closure.is_none() {
                        sibling::before_landing(
                            &store,
                            tool,
                            &repo,
                            build_role.may_build(),
                            follow.pin.is_none(),
                        )?
                    } else {
                        sibling::Drawn::for_tool(tool)
                    };
                    let build = build_role.follow_build(drawn.draw_from());
                    let mut value = match store
                        .follow_declared_for_build(&repo, closure, follow, &build)
                    {
                        Ok(mut value) => {
                            if *tool == "epr" {
                                if !drawn.attempts.is_empty() {
                                    value["siblingMiss"] = json!(drawn.attempts);
                                }
                                let source = if drawn.record.is_some() && value["followed"] == true
                                {
                                    Some("sibling")
                                } else if !drawn.attempts.is_empty()
                                    && value["gateRun"] == "local-locked-build"
                                {
                                    Some("local-build")
                                } else if value["followed"] == true
                                    || matches!(
                                        value["why"].as_str(),
                                        Some(
                                            "no epr source change since the landed head"
                                                | "the landed head is this checkout's HEAD"
                                        )
                                    )
                                {
                                    Some("installed")
                                } else {
                                    None
                                };
                                if let Some(source) = source {
                                    value["releaseSource"] = json!(source);
                                    value["selectedRelease"] = json!(current_cid(&store));
                                    eprintln!(
                                        "follow: {source} EPR release {}",
                                        value["selectedRelease"]
                                    );
                                }
                            }
                            if let (Some(record), Some(map)) = (drawn.record, value.as_object_mut())
                            {
                                map.insert("sibling".into(), record);
                            }
                            value
                        }
                        Err(refusal) => return Err(drawn.explain(refusal)),
                    };
                    if restart {
                        with_restart(
                            &mut value,
                            match defer_behind {
                                Some(parent) => {
                                    deferred_restart(&store, tool, before, &repo, parent)
                                }
                                None => {
                                    restart_after_landing(&store, tool, "follow", before, &repo)
                                }
                            },
                        );
                    }
                    value
                }
                None => {
                    serde_json::json!({"followed":false,"why":"device does not follow this tool"})
                }
            }
        }
        "migrate" => store.migrate()?,
        "install-launcher" => {
            if !options.contains_key("--registry") {
                let bins = store
                    .root()
                    .parent()
                    .map(|root| root.join("bin/bin-tools.json"));
                crate::device::declaration::store_with_bins(None, None, None, bins)
                    .map_err(argument)?
                    .apply()?;
            }
            let native = match options.get("--launcher") {
                Some(path) => PathBuf::from(path),
                None => store.landed_launcher()?,
            };
            let destination = options
                .get("--destination")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(std::env::var("CARGO_HOME").unwrap_or_else(|_| {
                        format!("{}/.cargo", std::env::var("HOME").unwrap_or_default())
                    }))
                    .join("bin")
                });
            store.install_launcher(&native, &destination, &registry, &repo()?)?
        }
        _ => return Err(argument(format!("unknown bin verb {verb}"))),
    };
    serde_json::to_string(&value).map_err(|e| argument(e.to_string()))
}

/// The committed current the store records, if any.
pub(crate) fn current_cid(store: &Store) -> Option<String> {
    std::fs::read(store.root().join("current.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|record| record["cid"].as_str().map(str::to_owned))
}

/// After a follow or forward land: when it moved current, run the hand command for the person,
/// and return what the restart did for the landing's record. A landing's exit status stays the
/// landing's (row 35, F1): a caller that parses the record keeps the landing, whatever the
/// daemon did, and a degraded device is said on stderr with its cure, written to the receipt
/// and read by `epr device status`.
fn restart_after_landing(
    store: &Store,
    tool: &str,
    trigger: &str,
    before: Option<String>,
    repo: &Path,
) -> Option<Value> {
    let after = current_cid(store);
    if after.is_none() || after == before {
        return None;
    }
    use crate::device::supervise::{after_landed, AfterLanding};
    match after_landed(
        repo,
        trigger,
        tool,
        after.as_deref(),
        None,
        crate::device::supervise::Caller::InLine,
    ) {
        AfterLanding::Untouched(_) => None,
        AfterLanding::Reported(report) => Some(report.json()),
    }
}

/// [`restart_after_landing`] for a follow whose caller the device ark may supervise: when the
/// follow moved current, the restart waits in a worker for `parent` to exit.
fn deferred_restart(
    store: &Store,
    tool: &str,
    before: Option<String>,
    repo: &Path,
    parent: u32,
) -> Option<Value> {
    let after = current_cid(store);
    if after.is_none() || after == before {
        return None;
    }
    use crate::device::supervise::{defer_after_landed, AfterLanding};
    match defer_after_landed(repo, "follow", tool, after.as_deref(), parent) {
        AfterLanding::Untouched(_) => None,
        AfterLanding::Reported(report) => Some(report.json()),
    }
}

/// `epr bin restart-after --tool T --repo R --wait-pid P --wait-start TICKS [--cid C]
/// [--wait-seconds S] [--expect-head H]`: the worker a deferred follow restart starts ([`deferred_restart`]); not
/// a command for a person. `--wait-seconds` bounds the wait for P (default
/// [`crate::device::supervise::DEFERRED_WAIT`]); the follow never passes it.
fn restart_after(options: &BTreeMap<&str, &str>, carried: bool) -> Result<String, Refusal> {
    let need = |flag: &str| {
        options
            .get(flag)
            .copied()
            .ok_or_else(|| argument(format!("restart-after requires {flag}")))
    };
    let number = |flag: &str| {
        need(flag)?
            .parse::<u64>()
            .map_err(|_| argument(format!("{flag} expects a number")))
    };
    let parent =
        u32::try_from(number("--wait-pid")?).map_err(|_| argument("--wait-pid is out of range"))?;
    let wait = match options.get("--wait-seconds") {
        Some(_) => std::time::Duration::from_secs(number("--wait-seconds")?),
        None => crate::device::supervise::DEFERRED_WAIT,
    };
    use crate::device::supervise::{after_parent_exit, unit_asker, AfterLanding};
    let expect = options.get("--expect-head").copied();
    // AK: a carried unit (a landing's, given the head its asker judged, or `--carried`) is named
    // after its asker, read from these arguments as its asker wrote them.
    let asker = if carried || expect.is_some() {
        Some(unit_asker(|flag| options.get(flag).copied()).map_err(argument)?)
    } else {
        None
    };
    let value = match after_parent_exit(
        Path::new(need("--repo")?),
        options.get("--trigger").copied().unwrap_or("follow"),
        need("--tool")?,
        options.get("--cid").copied(),
        (parent, number("--wait-start")?),
        wait,
        expect,
        asker,
    ) {
        AfterLanding::Untouched(_) => Value::Null,
        AfterLanding::Reported(report) => report.json(),
    };
    Ok(value.to_string())
}

/// Put the restart's report into a landing's record as `restart`.
fn with_restart(record: &mut Value, restart: Option<Value>) {
    if let (Some(map), Some(restart)) = (record.as_object_mut(), restart) {
        map.insert("restart".into(), restart);
    }
}

/// The cure for a sibling's release whose C this device cannot vouch for.
const ISA_C_CURE: &str =
    "the producer rebuilds under the declared target, or build for this device";

/// Before an explicit `land <cid>` or `pin --cid <cid>`: a held release drawn from a sibling
/// runs its own `epr doctor --exercise`, and a signal death, a timeout or any non-zero exit
/// refuses it. Executing the held bytes needs no sibling record, so the judgement survives a
/// restart.
///
/// Nothing is executed before the store's own verification (`Store::verified`, which hashes
/// every bin against the record and the record against its release CID) accepts the release: a
/// damaged or replaced file is left for the store to refuse. Provenance is read from the typed
/// record (`bin_store::Release`), and the release is judged when its original ingest or any later
/// one came from a sibling (`gateRun` `sibling:<device>`). A release only this device built is
/// not judged here.
fn judge_held(store: &Store, cid: &str) -> Result<(), Refusal> {
    if !store.verified(cid) {
        return Ok(());
    }
    let dir = store.root().join(cid);
    let Some(release) = std::fs::read(dir.join("record.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<bin_store::Release>(&bytes).ok())
    else {
        return Ok(());
    };
    let Some(gate) = std::iter::once(&release.provenance)
        .chain(&release.sources)
        .filter_map(|source| source.gate_run.as_deref())
        .find(|gate| gate.starts_with("sibling:"))
    else {
        return Ok(());
    };
    let refused = |why: String| Refusal {
        kind: "sibling-exercise-failed".into(),
        detail: format!(
            "release {cid} was drawn from a sibling ({gate}) and {why}; nothing was landed or \
             pinned; cure: {ISA_C_CURE}"
        ),
    };
    // Only epr carries an exercise of its own. Another tool's release ran at ingest, when it
    // named its source, and an ark that does not come up is set aside for the one before it.
    if store.tool() != "epr" {
        return Ok(());
    }
    if !release.bins.contains_key("epr") {
        return Err(refused("holds no epr to exercise".into()));
    }
    crate::exercise::judge(&dir.join("epr"), crate::exercise::TIMEOUT)
        .map_err(|verdict| refused(format!("its own {verdict}")))
}

/// Whether `manifest` declares a supervised `peer serve` running `tool`'s landed release: a
/// process on the tool's channel whose arguments begin `peer serve` (not `--check`).
pub(crate) fn declares_peer_serve(manifest: &ark_core::RuntimeManifest, tool: &str) -> bool {
    let channel = format!("bin:{tool}");
    manifest.processes.iter().any(|process| {
        matches!(&process.artifact, ark_core::ArtifactRef::Channel { channel_id } if *channel_id == channel)
            && process.argv.get(1..3) == Some(&["peer".to_owned(), "serve".to_owned()][..])
            && !process.argv.iter().any(|arg| arg == "--check")
    })
}

/// The landing policy the device's current manifest head sets for `tool`. An unreadable head
/// keeps the tolerance and says so: landing never fails on the manifest it cannot read.
pub(crate) fn peer_serving_policy(store: Result<ManifestStore, String>, tool: &str) -> PeerServing {
    match store.and_then(|store| store.read().map_err(|error| error.to_string())) {
        Ok(head) if declares_peer_serve(&head, tool) => PeerServing::Required,
        Ok(_) => PeerServing::Tolerated,
        Err(detail) => {
            eprintln!(
                "{tool} landing: device manifest unreadable ({detail}); a candidate whose peer \
                 check is unsupported or finds no device still lands with a note"
            );
            PeerServing::Tolerated
        }
    }
}

/// Open the epr custody store shared by daemon and device status.
pub(crate) fn daemon_store(
) -> Result<elohim_device_runtime::bin_store::Store, elohim_device_runtime::bin_store::Refusal> {
    elohim_device_runtime::bin_store::Store::from_environment(
        "epr",
        &elohim_device_runtime::bin_store::Registry::discover()?,
    )
}

/// Process table used to observe daemon owner lifetimes.
pub(crate) fn daemon_proc_root() -> PathBuf {
    session::proc_root()
}

/// Follow-from-sibling: before `bin follow` compiles epr, take the release an admitted sibling
/// landed for the same commit, drawn by exact output CID through this device's `epr peer serve`.
/// The sibling's word is never the authority: the drawn bytes must make the release CID its
/// Produce named before anything is ingested, and ingest then verifies them like any other bytes.
pub(crate) mod sibling {
    #[cfg(feature = "peer")]
    use super::ISA_C_CURE;
    use super::{Refusal, Store};
    use serde_json::Value;
    use std::path::Path;
    #[cfg(feature = "peer")]
    use std::path::PathBuf;

    /// The knob that makes a host that can build draw from a sibling first.
    #[cfg(feature = "peer")]
    pub(crate) const FOLLOW_SIBLING_ENV: &str = "EPR_FOLLOW_SIBLING";
    /// The bins one sibling must hold for one release before it is taken.
    #[cfg(feature = "peer")]
    pub(crate) const BINS: [&str; 2] = ["epr", "bin-launch"];

    /// The bins one sibling must hold for one release of `tool`; none for a tool that no
    /// sibling offers. The first is the one the store ingests and asks for its identity.
    #[cfg(feature = "peer")]
    pub(crate) fn bins_of(tool: &str) -> &'static [&'static str] {
        match tool {
            "epr" => &BINS,
            "ark" => &["ark"],
            _ => &[],
        }
    }
    /// The cure for an offer whose statement cannot be read here.
    #[cfg(feature = "peer")]
    const RE_PUT: &str = "the sibling re-puts the release with an epr that writes env:requires-doc";

    /// The instruction-set baseline a release's C is built at, by Rust target triple (row 29.2:
    /// C compiles at the baseline the Rust target already has). A sibling's bin is drawn only
    /// when its Produce's `env:isa-c` equals the entry for this epr's own target; a target with
    /// no entry draws nothing from a sibling and builds for itself.
    #[cfg(feature = "peer")]
    const C_BASELINES: [(&str, &str); 1] = [("x86_64-unknown-linux-gnu", "x86-64")];

    /// The target triple this epr was compiled for, exactly as cargo named it to `build.rs`.
    /// Never synthesised from `cfg` predicates: GNU x32 (`x86_64-unknown-linux-gnux32`) also
    /// satisfies x86_64, linux and gnu, and must not read as the x86_64 baseline.
    #[cfg(feature = "peer")]
    pub(crate) const OWN_TARGET: &str = env!("EPR_CLI_TARGET");

    /// The baseline [`C_BASELINES`] holds for `target`, with the triple it was found under.
    #[cfg(feature = "peer")]
    pub(crate) fn c_baseline(target: Option<&str>) -> Option<(&'static str, &'static str)> {
        C_BASELINES
            .into_iter()
            .find(|(triple, _)| Some(*triple) == target)
    }

    /// Whether `stated`, one bin's `env:isa-c`, is the baseline this device knows for `target`.
    /// Missing, unknown and different values are each an unmeasured requirement: no CPU level
    /// is computed or compared, only the one declared value.
    #[cfg(feature = "peer")]
    pub(crate) fn isa_c_admits(
        bin: &str,
        offer: &Offer,
        stated: Option<&str>,
        target: Option<&str>,
    ) -> Result<(), String> {
        let whose = format!("{bin} of release {} from {}", offer.release, offer.device);
        let Some((triple, baseline)) = c_baseline(target) else {
            return Err(format!(
                "unmeasured-requirement: {whose} cannot be judged: this epr knows no C baseline \
                 for its target ({}), so it reads no env:isa-c as measured; cure: {ISA_C_CURE}",
                target.unwrap_or("unnamed")
            ));
        };
        match stated {
            Some(value) if value == baseline => Ok(()),
            Some(value) => Err(format!(
                "unmeasured-requirement: {whose} records env:isa-c={}, not {baseline}, the \
                 C baseline this epr knows for {triple}, so the instruction set its C needs is \
                 unmeasured here; cure: {ISA_C_CURE}",
                as_written(value)
            )),
            None => Err(format!(
                "unmeasured-requirement: {whose} records no env:isa-c, so the instruction set \
                 its C was compiled at is unmeasured (this device draws only env:isa-c=\
                 {baseline}, the C baseline of {triple}); cure: {ISA_C_CURE}"
            )),
        }
    }

    /// What the draw left for the follow that runs after it.
    #[derive(Debug)]
    pub(crate) struct Drawn {
        /// The draw, reported on the follow's result as `sibling`.
        pub record: Option<Value>,
        /// The sibling device(s) whose offers were read, or the generic builder source.
        draw_from: String,
        /// Sibling-path gaps retained for the final refusal as well as the immediate line.
        pub(super) attempts: Vec<String>,
    }

    impl Default for Drawn {
        fn default() -> Self {
            Self {
                record: None,
                draw_from: "a builder device".into(),
                attempts: Vec::new(),
            }
        }
    }

    impl Drawn {
        pub(crate) fn for_tool(tool: &str) -> Self {
            Self {
                record: None,
                draw_from: fallback_source(tool),
                attempts: Vec::new(),
            }
        }

        pub(crate) fn draw_from(&self) -> &str {
            &self.draw_from
        }

        /// Return the follow's refusal with the sibling answers retained as attempted paths.
        pub(crate) fn explain(self, mut refusal: Refusal) -> Refusal {
            if !self.attempts.is_empty() {
                refusal.detail.push_str("; sibling attempts: ");
                refusal.detail.push_str(&self.attempts.join("; "));
            }
            refusal
        }
    }

    pub(crate) fn fallback_source(tool: &str) -> String {
        #[cfg(feature = "peer")]
        if !bins_of(tool).is_empty() {
            return "a builder device".into();
        }
        format!("no sibling path for {tool}")
    }

    #[cfg(feature = "peer")]
    pub(crate) fn refused(kind: &str, detail: impl Into<String>) -> Refusal {
        Refusal {
            kind: kind.into(),
            detail: detail.into(),
        }
    }

    /// Whether `bin follow --tool <tool>` draws from a sibling before building, with the one line
    /// that says which path and why; `None` for a tool with no sibling path.
    #[cfg(feature = "peer")]
    pub(crate) fn path(tool: &str, can_build: bool, knob: Option<&str>) -> Option<(bool, String)> {
        if bins_of(tool).is_empty() {
            return None;
        }
        Some(match (can_build, knob == Some("1")) {
            (false, _) => (
                true,
                format!(
                    "follow: drawing {tool} from a sibling first: this host resolves no cargo pool"
                ),
            ),
            (true, true) => (
                true,
                format!("follow: drawing {tool} from a sibling first: {FOLLOW_SIBLING_ENV}=1"),
            ),
            (true, false) => (
                false,
                format!(
                    "follow: building {tool} locally: this host resolves a cargo pool \
                     ({FOLLOW_SIBLING_ENV}=1 draws from a sibling first)"
                ),
            ),
        })
    }

    /// One sibling's landed release for a commit: every one of its tool's bins by output CID.
    #[cfg(feature = "peer")]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct Offer {
        pub device: String,
        pub release: String,
        /// The tool's bins in its registry's order, the first being the tool itself.
        pub bins: Vec<String>,
        pub outputs: std::collections::BTreeMap<String, String>,
        /// What each bin's Produce stated it needs, read before anything is fetched.
        pub requires: std::collections::BTreeMap<String, Stated>,
        pub at: String,
    }

    /// One bin's statement of what it needs: the `env:requires` CID and the document itself
    /// as it crossed inline (`env:requires-doc`). Both are the sibling's word until checked.
    #[cfg(feature = "peer")]
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub(crate) struct Stated {
        pub cid: Option<String>,
        pub doc: Option<String>,
        /// The Produce's `env:gaps`: what its recorder could not measure.
        pub gaps: Vec<String>,
        /// The Produce's `env:isa-c`: the C baseline its producer checked the build against.
        pub isa_c: Option<String>,
        /// The epr Produce's `env:payload-formats`: formats that release opens. `None` is the
        /// historical statement made by every release before the slot existed: directory-v1.
        pub payload_formats: Option<String>,
    }

    /// The requirement axes a recorder's gap can leave unmeasured: a gap named `<axis>` or
    /// `<axis>.<detail>` (such as `isa.x86.partial-decode`) means the statement says nothing
    /// trustworthy about that axis, however well its other clauses read.
    #[cfg(all(test, feature = "peer"))]
    pub(crate) fn unmeasured_axis_for_test(gap: &str) -> Option<&'static str> {
        unmeasured_axis(gap)
    }

    #[cfg(feature = "peer")]
    pub(crate) fn unmeasured_axis(gap: &str) -> Option<&'static str> {
        use host_contract::names::axis;
        [
            axis::ARCH,
            axis::OS,
            axis::ISA_X86,
            axis::KERNEL_LINUX,
            axis::ABI_LIBC,
            axis::ABI_LOADER,
            axis::LIB,
        ]
        .into_iter()
        .find(|name| {
            gap.strip_prefix(name).is_some_and(|rest| {
                // `<axis>.observed.*` is a gap in what the bytes were seen to use, beside a
                // declared requirement that stays measured (extract_declared.rs).
                (rest.is_empty() || rest.starts_with('.')) && !rest.starts_with(".observed")
            })
        })
    }

    /// Whether `release` is one CID-shaped token: non-empty ASCII letters and digits only, so it
    /// can name a directory without leaving the one it is joined to, and be printed as it stands.
    #[cfg(feature = "peer")]
    pub(crate) fn names_one_release(release: &str) -> bool {
        (1..=128).contains(&release.len()) && release.bytes().all(|b| b.is_ascii_alphanumeric())
    }

    /// The newest offer [`offers`] lists.
    #[cfg(all(test, feature = "peer"))]
    pub(crate) fn select(
        rows: &[crate::peer::SiblingArtifact],
        me: &str,
        commit: &str,
    ) -> Option<Offer> {
        offers(rows, me, commit, &BINS).into_iter().next()
    }

    /// The releases that could be drawn for `commit`, newest first: among admitted siblings'
    /// crossed Produces stamped with `env:release` and `env:release-bin`, every
    /// (device, release) that holds every one of `bins`. `me`'s own records are never offers. Admission
    /// is judged per offer afterwards, so a newer offer this host cannot run never hides an
    /// older one it can.
    #[cfg(feature = "peer")]
    pub(crate) fn offers(
        rows: &[crate::peer::SiblingArtifact],
        me: &str,
        commit: &str,
        bins: &[impl AsRef<str>],
    ) -> Vec<Offer> {
        let bins: Vec<String> = bins.iter().map(|bin| bin.as_ref().to_owned()).collect();
        let mut offers = std::collections::BTreeMap::<(String, String), Offer>::new();
        for row in rows {
            let (Some(release), Some(bin)) = (&row.release, &row.release_bin) else {
                continue;
            };
            if row.device == me || row.commit != commit || !bins.contains(bin) {
                continue;
            }
            // The release names a directory under `incoming`. It comes from a sibling's record,
            // so anything that is not one CID-shaped token is no offer.
            if !names_one_release(release) {
                continue;
            }
            let offer = offers
                .entry((row.device.clone(), release.clone()))
                .or_insert_with(|| Offer {
                    device: row.device.clone(),
                    release: release.clone(),
                    bins: bins.clone(),
                    outputs: std::collections::BTreeMap::new(),
                    requires: std::collections::BTreeMap::new(),
                    at: String::new(),
                });
            // Rows arrive in flow order, so a later record of the same bin stands, and its
            // statement with it.
            offer.outputs.insert(bin.clone(), row.output.clone());
            offer.requires.insert(
                bin.clone(),
                Stated {
                    cid: row.requires.clone(),
                    doc: row.requires_doc.clone(),
                    gaps: row.gaps.clone(),
                    isa_c: row.isa_c.clone(),
                    payload_formats: row.payload_formats.clone(),
                },
            );
            if row.at > offer.at {
                offer.at.clone_from(&row.at);
            }
        }
        let mut complete: Vec<Offer> = offers
            .into_values()
            .filter(|offer| bins.iter().all(|bin| offer.outputs.contains_key(bin)))
            .collect();
        // Newest first; among equally new, the lower release CID first, as before.
        complete.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.release.cmp(&b.release)));
        complete
    }

    /// Before `follow` or `bootstrap` lands: decide the path, say it, and draw when the path is
    /// sibling-first and no stored release already serves the checkout's HEAD. A gap falls back to the follow's own build; a sibling
    /// whose bytes do not make the release it named refuses the whole follow.
    #[cfg(feature = "peer")]
    pub(crate) fn before_landing(
        store: &Store,
        tool: &str,
        repo: &Path,
        may_build: bool,
        current_allowed: bool,
    ) -> Result<Drawn, Refusal> {
        let layout = elohim_device_runtime::layout::resolve();
        let has_pool = layout.as_ref().is_ok_and(|l| l.cargo_pool().is_some());
        let can_build = may_build && has_pool;
        let knob = std::env::var(FOLLOW_SIBLING_ENV).ok();
        let Some((first, mut why)) = path(tool, can_build, knob.as_deref()) else {
            return Ok(Drawn::for_tool(tool));
        };
        if !may_build {
            why =
                format!("follow: drawing {tool} from a sibling first: this device does not build");
        }
        // A builder can reuse verified bytes without opting into a network draw.
        let kept_only = !first;
        if kept_only {
            if !not_run_dir(tool).is_ok_and(|dir| dir.is_dir()) {
                eprintln!("{why}");
                return Ok(Drawn::for_tool(tool));
            }
            why = format!("follow: checking kept {tool} bytes before a local build");
        }
        let commit = store.source_state(repo)?["head"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| refused("source-mismatch", "no source HEAD"))?;
        if store.holds_verified_for(&commit)
            || (current_allowed && store.installed_covers(repo, &commit)?)
        {
            eprintln!("follow: {tool} for {commit} is already held; nothing to draw or build");
            return Ok(Drawn::for_tool(tool));
        }
        // Row 14: the follow lands only a published HEAD, so a draw for one that is not (or for
        // one a stale remote-tracking ref hides) is bytes paid for a refusal. Nothing is fetched.
        let published = match store.published_on(repo, &commit) {
            Ok(reference) => reference,
            Err(detail) => {
                let gap = format!("unpublished: {detail}");
                eprintln!("follow: nothing drawn from a sibling ({gap})");
                return Ok(Drawn {
                    attempts: vec![gap],
                    ..Drawn::for_tool(tool)
                });
            }
        };
        // Finding 5: say which ref made HEAD published, and when it is only a local branch.
        let local = if elohim_device_runtime::bin_store::is_local_ref(&published) {
            " (a local branch only: not on any remote-tracking publishedRef as of the last fetch)"
        } else {
            ""
        };
        if may_build {
            eprintln!("{why}; {commit} is published on {published}{local}");
        }
        let incoming = layout
            .ok()
            .and_then(|l| l.incoming().ok())
            .or_else(|| {
                store
                    .root()
                    .parent()
                    .map(|p| p.join(elohim_device_runtime::layout::INCOMING_DIR))
            })
            .ok_or_else(|| refused("layout-no-data-home", "no incoming directory to draw into"))?;
        let mut answered = Vec::new();
        match draw(store, repo, &commit, &incoming, &mut answered, kept_only) {
            Ok(record) => {
                if !may_build {
                    eprintln!("{why}; {commit} is published on {published}{local}");
                }
                Ok(Drawn {
                    record: Some(record),
                    draw_from: draw_from(&answered),
                    attempts: Vec::new(),
                })
            }
            Err(Draw::Gap(gap)) => {
                eprintln!(
                    "follow: nothing drawn from a sibling ({gap}); {}",
                    if !may_build {
                        "this device does not build"
                    } else if can_build {
                        "building locally"
                    } else {
                        "trying a local build"
                    }
                );
                Ok(Drawn {
                    record: None,
                    draw_from: draw_from(&answered),
                    attempts: vec![gap],
                })
            }
            Err(Draw::Refused(refusal)) => Err(refusal),
        }
    }

    #[cfg(not(feature = "peer"))]
    pub(crate) fn before_landing(
        _store: &Store,
        tool: &str,
        _repo: &Path,
        _may_build: bool,
        _current_allowed: bool,
    ) -> Result<Drawn, Refusal> {
        Ok(Drawn::for_tool(tool))
    }

    #[cfg(feature = "peer")]
    pub(crate) enum Draw {
        /// Nothing was drawn and nothing was ingested; the follow may still build.
        Gap(String),
        /// The sibling's bytes are not what it promised, or the store refused them.
        Refused(Refusal),
    }

    #[cfg(feature = "peer")]
    fn draw(
        store: &Store,
        repo: &Path,
        commit: &str,
        incoming: &Path,
        answered: &mut Vec<String>,
        kept_only: bool,
    ) -> Result<Value, Draw> {
        let mut found = crate::peer::custody_artifacts(repo, None)
            .map_err(|e| Draw::Gap(format!("no-record: {e}")))?;
        let bins = bins_of(store.tool());
        if let Some(view) =
            crate::device::updates::cached_admission(repo, &found.served_root).map_err(Draw::Gap)?
        {
            found.rows.retain(|r| view.admits_device(&r.device));
        }
        // A put names the commit its device landed; a tool whose sources that commit did not
        // touch was built from the older one asked for here.
        for row in &mut found.rows {
            if row
                .release_bin
                .as_deref()
                .is_some_and(|bin| bins.contains(&bin))
                && store.built_from(repo, &row.commit, commit)
            {
                commit.clone_into(&mut row.commit);
            }
        }
        let mut offers = offers(&found.rows, &found.device, commit, bins);
        let kept = not_run_dir(store.tool()).map_err(Draw::Gap)?;
        if kept_only {
            offers.retain(|offer| is_kept(&kept, offer));
        }
        if offers.is_empty() {
            let mut candidates: Vec<_> = found
                .rows
                .iter()
                .filter(|row| {
                    row.device != found.device
                        && row.release.as_deref().is_some_and(names_one_release)
                        && row
                            .release_bin
                            .as_ref()
                            .is_some_and(|bin| bins.contains(&bin.as_str()))
                })
                .collect();
            candidates.sort_by(|a, b| b.at.cmp(&a.at));
            let launchers: std::collections::BTreeSet<_> = candidates
                .iter()
                .filter(|row| row.release_bin.as_deref() == Some("bin-launch"))
                .map(|row| (&row.device, &row.commit, &row.release))
                .collect();
            let why = if let ([bin], Some(row)) = (bins, candidates.first()) {
                format!(
                    "no sibling release of {bin} for {commit}; the newest offered is {} from {} \
                     at {}",
                    row.release.as_deref().unwrap_or_default(),
                    row.device,
                    row.commit
                )
            } else if candidates.iter().any(|row| row.commit == commit) {
                format!("incomplete pair: no single sibling release holds both epr and bin-launch for {commit}")
            } else if let Some(row) = candidates.iter().find(|row| {
                row.release_bin.as_deref() == Some("epr")
                    && launchers.contains(&(&row.device, &row.commit, &row.release))
            }) {
                let offered = row.input.as_deref().unwrap_or("unmeasured");
                let why = format!("off-revision release {} from {} at {} (native input {offered}); checkout requires exact commit {commit}", row.release.as_deref().unwrap_or_default(), row.device, row.commit);
                eprintln!("follow: {why}");
                let comparison = match crate::artifact::local_epr_input(repo) {
                    Ok(input) if Some(&input) == row.input.as_ref() => {
                        format!("checkout native input {input} matches")
                    }
                    Ok(input) if row.input.is_some() => {
                        format!("native input mismatch: checkout {input}, sibling {offered}")
                    }
                    Ok(input) => format!("checkout native input {input}; sibling input unmeasured"),
                    Err(error) => format!("checkout native input unavailable: {error}"),
                };
                format!("{why}; {comparison}")
            } else if let Some(row) = candidates.first() {
                format!("incomplete pair: sibling {} at {} has no matching epr and bin-launch; checkout requires {commit}", row.device, row.commit)
            } else {
                format!("peer unavailable: no admitted sibling release for {commit} in the custody records")
            };
            return Err(Draw::Gap(format!("no-offer: {why}")));
        }
        on_this_device(repo, store.tool(), |judges| {
            answered.extend(
                offers
                    .iter()
                    .filter(|offer| admissible(offer, judges.payload_format, judges.admit).is_ok())
                    .map(|offer| offer.device.clone()),
            );
            answered.sort();
            answered.dedup();
            if kept_only {
                let local = |output: &str, dest: &Path| {
                    from_kept(&kept, output, dest)
                        .then_some(())
                        .ok_or_else(|| "kept bytes changed".to_string())
                };
                let judges = Judges {
                    fetch: &local,
                    payload_format: judges.payload_format,
                    admit: judges.admit,
                    staged: judges.staged,
                };
                return draw_first(store, repo, commit, incoming, &offers, &judges);
            }
            draw_first(store, repo, commit, incoming, &offers, judges)
        })
        .map_err(Draw::Gap)?
    }

    /// Run `judge` with this device's own judges for `tool`: its observed host, its peer daemon's
    /// fetch, and, for epr, the payload store a release must be able to open.
    #[cfg(feature = "peer")]
    pub(crate) fn on_this_device<T>(
        repo: &Path,
        tool: &str,
        judge: impl FnOnce(&Judges<'_>) -> T,
    ) -> Result<T, String> {
        let payload_format = if tool == "epr" {
            crate::peer::payload_store_dir(&crate::peer::Options::default())
                .map_err(|e| e.to_string())
                .and_then(|dir| crate::payload::existing_format(&dir).map_err(|e| e.to_string()))
                .map_err(|e| format!("payload-store: {e}"))?
        } else {
            None
        };
        let host = ark_supervisor::host::observe_host();
        Ok(judge(&Judges {
            payload_format,
            admit: &|_bin, document| admit_on(&host, document),
            fetch: &|output, dest| {
                if not_run_dir(tool).is_ok_and(|not_run| from_kept(&not_run, output, dest)) {
                    return Ok(());
                }
                crate::artifact::fetch_output(repo, output, dest).map_err(|e| e.to_string())
            },
            staged: &|bin, bytes| staged_admit(&host, bin, bytes),
        }))
    }

    #[cfg(feature = "peer")]
    pub(crate) fn draw_from(answered: &[String]) -> String {
        if answered.is_empty() {
            "a builder device".into()
        } else {
            answered.join(", ")
        }
    }

    /// How a draw judges and moves bytes: `admit` judges an offer's verified statement on this
    /// host before anything is fetched, `fetch` copies an output CID to a destination, and
    /// `staged` judges what the fetched bytes themselves require before either is executed.
    #[cfg(feature = "peer")]
    pub(crate) struct Judges<'a> {
        /// This device's existing payload-store format; `None` means no store exists yet.
        pub payload_format: Option<crate::payload::PayloadFormat>,
        pub admit: &'a Admit<'a>,
        pub fetch: &'a dyn Fn(&str, &Path) -> Result<(), String>,
        pub staged: &'a Admit<'a>,
    }

    /// The residual's cheap half: the statement that admitted an offer is the producing
    /// sibling's own word, so before either drawn binary is executed (ingest runs
    /// `epr --version`), this device re-extracts what the staged bytes require and judges that
    /// on this host: libc, loader, kernel, libraries and architecture, which the bytes alone
    /// establish. isa.x86 is left out: what a host must have there is what the build declared
    /// (extract_declared.rs), already judged from the stated document, and the bytes'
    /// instruction union includes code behind runtime CPUID checks.
    #[cfg(feature = "peer")]
    fn staged_admit(host: &host_contract::Provides, bin: &str, bytes: &[u8]) -> Result<(), String> {
        let (document, _partial) = crate::artifact::staged_requires(Path::new(bin), bytes)?;
        let mut clauses: Vec<serde_json::Value> = serde_json::from_slice(&document)
            .map_err(|e| format!("re-extracted requirement is not a clause array: {e}"))?;
        clauses.retain(|clause| clause["axis"] != host_contract::names::axis::ISA_X86);
        let document = serde_json::to_vec(&clauses).map_err(|e| e.to_string())?;
        admit_on(host, &document)
    }

    /// Finding 3: judge `offers` (newest first) in turn and draw the first this host admits;
    /// nothing is fetched for an offer it does not. With none admissible, the gap is the newest
    /// offer's, followed by every older one's.
    #[cfg(feature = "peer")]
    pub(crate) fn draw_first(
        store: &Store,
        repo: &Path,
        commit: &str,
        incoming: &Path,
        offers: &[Offer],
        judges: &Judges<'_>,
    ) -> Result<Value, Draw> {
        let offer = first_admissible(commit, offers, judges)?;
        take(
            store,
            repo,
            commit,
            incoming,
            offer,
            judges.fetch,
            judges.staged,
        )
    }

    #[cfg(feature = "peer")]
    fn first_admissible<'a>(
        commit: &str,
        offers: &'a [Offer],
        judges: &Judges<'_>,
    ) -> Result<&'a Offer, Draw> {
        let mut gaps = Vec::new();
        for offer in offers {
            match admissible(offer, judges.payload_format, judges.admit) {
                Ok(()) => return Ok(offer),
                Err(gap) => gaps.push(gap),
            }
        }
        let mut gaps = gaps.into_iter();
        let newest = gaps
            .next()
            .unwrap_or_else(|| format!("no-offer: no release offered for {commit}"));
        let older: Vec<String> = gaps.collect();
        Err(Draw::Gap(if older.is_empty() {
            newest
        } else {
            format!(
                "{newest}; and {} older offer(s): {}",
                older.len(),
                older.join("; ")
            )
        }))
    }

    /// Where an unattended fetch keeps the bytes of `tool`, which nothing here has run. It is
    /// outside every store, so no epr can take them for a held release or make them current: an
    /// install copies them from here instead of from the sibling, and then does all it does with
    /// bytes from a sibling.
    #[cfg(feature = "peer")]
    pub(crate) fn not_run_dir(tool: &str) -> Result<PathBuf, String> {
        elohim_device_runtime::layout::resolve()
            .and_then(|layout| layout.incoming())
            .map(|incoming| incoming.join("not-run").join(tool))
            .map_err(|e| e.to_string())
    }

    /// Another device's own words, for a message a person or a session reads: as they stand when
    /// they are one short token, else quoted, escaped and cut.
    #[cfg(feature = "peer")]
    fn as_written(text: &str) -> String {
        const MOST: usize = 48;
        let token = |c: char| c.is_ascii_alphanumeric() || "-_.:+".contains(c);
        if text.len() <= MOST && text.chars().all(token) {
            return text.to_owned();
        }
        let cut: String = text.chars().take(MOST).collect();
        let more = if cut.len() < text.len() { "..." } else { "" };
        format!("\"{}{more}\"", cut.escape_default())
    }

    /// Fetch and check the first admissible offer as [`draw_first`] does, but run nothing: its
    /// bytes go to `not_run` and cannot be executed there. What was kept before stays, so a move
    /// that fails loses nothing; the caller removes it with [`keep_only`] once this one is named.
    #[cfg(feature = "peer")]
    pub(crate) fn keep_first<'a>(
        store: &Store,
        commit: &str,
        incoming: &Path,
        offers: &'a [Offer],
        judges: &Judges<'_>,
        not_run: &Path,
    ) -> Result<&'a Offer, Draw> {
        use std::os::unix::fs::PermissionsExt;
        let offer = first_admissible(commit, offers, judges)?;
        let (staging, _) = stage(store, commit, incoming, offer, judges.fetch, judges.staged)?;
        let kept = not_run.join(&offer.release);
        offer
            .outputs
            .keys()
            .try_for_each(|bin| {
                let not_executable = std::fs::Permissions::from_mode(0o600);
                std::fs::set_permissions(staging.path().join(bin), not_executable)
            })
            .and_then(|()| std::fs::create_dir_all(not_run))
            // Only a damaged copy of this same release is in the way: a whole one is not fetched.
            .and_then(|()| match std::fs::remove_dir_all(&kept) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => std::fs::rename(staging.path(), &kept),
            })
            .map_err(|e| Draw::Gap(format!("local-store: {}: {e}", not_run.display())))?;
        Ok(offer)
    }

    /// Whether `not_run` keeps the exact bytes of `offer`, which made its release when they came.
    #[cfg(feature = "peer")]
    pub(crate) fn is_kept(not_run: &Path, offer: &Offer) -> bool {
        names_one_release(&offer.release)
            && offer.outputs.iter().all(|(bin, output)| {
                std::fs::read(not_run.join(&offer.release).join(bin)).is_ok_and(|bytes| {
                    eprfs_core::BlobCid::compute_bytes(&bytes).to_string() == *output
                })
            })
    }

    /// Remove every release from `not_run` but `release`.
    #[cfg(feature = "peer")]
    pub(crate) fn keep_only(not_run: &Path, release: Option<&str>) -> std::io::Result<()> {
        let entries = match std::fs::read_dir(not_run) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            if entry.file_name().to_str() != release {
                std::fs::remove_dir_all(entry.path())?;
            }
        }
        Ok(())
    }

    /// Copy one bin from `not_run` to `dest` when it is exactly `output`.
    #[cfg(feature = "peer")]
    pub(crate) fn from_kept(not_run: &Path, output: &str, dest: &Path) -> bool {
        let (Ok(releases), Some(bin)) = (std::fs::read_dir(not_run), dest.file_name()) else {
            return false;
        };
        releases.flatten().any(|release| {
            std::fs::read(release.path().join(bin)).is_ok_and(|bytes| {
                eprfs_core::BlobCid::compute_bytes(&bytes).to_string() == output
                    && std::fs::write(dest, &bytes).is_ok()
            })
        })
    }

    /// Judge one verified requirement document against this host's observation, with the
    /// envelope's own admission (what `ark host admit --requires` runs). Only the failed
    /// requirement leaves: the host's inventory is never printed or recorded.
    #[cfg(feature = "peer")]
    pub(crate) fn admit_on(host: &host_contract::Provides, document: &[u8]) -> Result<(), String> {
        admitted_requirements(host, document).map(|_| ())
    }

    #[cfg(feature = "peer")]
    pub(crate) fn admitted_requirements(
        host: &host_contract::Provides,
        document: &[u8],
    ) -> Result<host_contract::Requires, String> {
        use elohim_epr::verdict::{CheckOutcome, Decision};
        let requires: host_contract::Requires = serde_json::from_slice(document)
            .map_err(|e| format!("the requirement is not a clause array: {e}"))?;
        let verdict = ark_supervisor::admission::admit_recorded_requirements(Some(&requires), host);
        if verdict.decision == Decision::Permit {
            return Ok(requires);
        }
        let failed: Vec<String> = verdict
            .witness
            .checks
            .iter()
            .filter(|check| check.outcome == CheckOutcome::Failed)
            .map(|check| {
                let axis = check
                    .check_id
                    .strip_prefix("host-compatibility:")
                    .unwrap_or(&check.check_id);
                match check
                    .observed
                    .as_ref()
                    .and_then(|o| o.get("required"))
                    .map(|r| r.get("predicate").unwrap_or(r))
                {
                    Some(required) => format!("{axis:?} {} (requires {required})", check.summary),
                    // Admission demands some axes of every statement (arch, os).
                    None => format!(
                        "{axis:?} {}: the statement records no {axis:?} clause",
                        check.summary
                    ),
                }
            })
            .collect();
        Err(if failed.is_empty() {
            "admission declined without a failed check".into()
        } else {
            failed.join("; ")
        })
    }

    /// Judges one bin's verified requirement document on this host: `(bin, document)` to
    /// `Ok`, or the unmet requirement.
    #[cfg(feature = "peer")]
    pub(crate) type Admit<'a> = dyn Fn(&str, &[u8]) -> Result<(), String> + 'a;

    /// Whether the release opens this device's existing payload store. The missing slot on every
    /// older release means directory-v1 only. With no store yet there is no format to preserve,
    /// and the landed binary may create the new store in whichever format it chooses.
    #[cfg(feature = "peer")]
    pub(crate) fn payload_store_admits(
        offer: &Offer,
        device_format: Option<crate::payload::PayloadFormat>,
    ) -> Result<(), String> {
        let Some(device_format) = device_format else {
            return Ok(());
        };
        // Only an epr opens the payload store.
        if !offer.outputs.contains_key("epr") {
            return Ok(());
        }
        let stated = offer
            .requires
            .get("epr")
            .and_then(|statement| statement.payload_formats.as_deref())
            .unwrap_or("directory-v1");
        let mut formats = Vec::new();
        for name in stated.split(',') {
            let Some(format) = crate::payload::PayloadFormat::parse(name) else {
                return Err(format!(
                    "refused: release states invalid payload format {}; this device's \
                     payload store is {device_format}",
                    as_written(name)
                ));
            };
            if formats.contains(&format) {
                return Err(format!(
                    "refused: release states payload format {name} more than once; this device's \
                     payload store is {device_format}"
                ));
            }
            formats.push(format);
        }
        super::payload_formats_admit(&formats, device_format)
    }

    /// Row 12: whether this device can run every bin of `offer`, judged from what each bin's
    /// Produce stated, before a byte is fetched. `admit` judges one verified document on this
    /// host. A bin that stated nothing, whose statement did not cross, or whose statement does
    /// not make the CID its Produce named is not drawn: an honest draw never pays for bytes on
    /// an unread statement. Every answer here is a gap, so the follow may still build.
    #[cfg(feature = "peer")]
    pub(crate) fn admissible(
        offer: &Offer,
        payload_format: Option<crate::payload::PayloadFormat>,
        admit: &Admit<'_>,
    ) -> Result<(), String> {
        payload_store_admits(offer, payload_format)?;
        for bin in offer.bins.iter().map(String::as_str) {
            let stated = offer.requires.get(bin).cloned().unwrap_or_default();
            let Some(cid) = stated.cid else {
                return Err(format!(
                    "unmeasured-requirement: {bin} of release {} from {} records no \
                     env:requires; cure: {RE_PUT}",
                    offer.release, offer.device
                ));
            };
            // Every message below may name it as it stands.
            if !names_one_release(&cid) {
                return Err(format!(
                    "unmeasured-requirement: {bin} records env:requires={}, which is not a CID; \
                     cure: {RE_PUT}",
                    as_written(&cid)
                ));
            }
            let Some(doc) = stated.doc else {
                return Err(format!(
                    "unmeasured-requirement: {bin} requirement {cid} did not cross with its \
                     Produce (offer predates requires-doc, or the document is over the inline \
                     cap); cure: {RE_PUT}"
                ));
            };
            let document = crate::artifact::requires_inline_doc(&cid, &doc).map_err(|why| {
                format!(
                    "unverifiable-requirement: {bin} of release {} from {}: {why}; cure: {RE_PUT}",
                    offer.release, offer.device
                )
            })?;
            // An honest recorder that could not measure an axis says so in env:gaps and leaves
            // the axis out of its statement; the remaining clauses passing proves nothing
            // about it (a partial ISA decode can hide an instruction this host lacks).
            if let Some((gap, axis)) = stated
                .gaps
                .iter()
                .find_map(|gap| unmeasured_axis(gap).map(|axis| (gap, axis)))
            {
                return Err(format!(
                    "unmeasured-requirement: {bin} of release {} from {} records gap {}, so \
                     its {axis} requirement is unmeasured; cure: build for this device",
                    offer.release,
                    offer.device,
                    as_written(gap)
                ));
            }
            // Row 29.2: the statement is read from the Rust-visible bytes, and the C a release
            // links can still need a newer CPU than its clauses say. Only the producer's checked
            // marker vouches for that, so a bin without it is never fetched.
            isa_c_admits(bin, offer, stated.isa_c.as_deref(), Some(OWN_TARGET))?;
            admit(bin, &document).map_err(|unmet| {
                format!(
                    "requirement-unmet: {bin} of release {} from {} cannot run here: {unmet}; \
                     cure: build for this device, or draw an offer built for it",
                    offer.release, offer.device
                )
            })?;
        }
        Ok(())
    }

    /// [`admissible`], then [`take`]: the offer's statement is read and judged on this host
    /// before `fetch` is called once. Test fixtures stage shell scripts, which no extraction
    /// reads, so this form accepts the staged bytes as fetched; [`draw_first`] takes the judge.
    #[cfg(all(test, feature = "peer"))]
    pub(crate) fn draw_offer(
        store: &Store,
        repo: &Path,
        commit: &str,
        incoming: &Path,
        offer: &Offer,
        admit: &Admit<'_>,
        fetch: &dyn Fn(&str, &Path) -> Result<(), String>,
    ) -> Result<Value, Draw> {
        draw_first(
            store,
            repo,
            commit,
            incoming,
            std::slice::from_ref(offer),
            &Judges {
                payload_format: None,
                admit,
                fetch,
                staged: &|_, _| Ok(()),
            },
        )
    }

    /// Bring `offer`'s bins into a directory of their own with `fetch` (exact output CID to
    /// destination), refuse bytes that do not make the release it named, and judge what they
    /// require with `staged`. Nothing is executed. The second value is the bytes received.
    #[cfg(feature = "peer")]
    fn stage(
        store: &Store,
        commit: &str,
        incoming: &Path,
        offer: &Offer,
        fetch: &dyn Fn(&str, &Path) -> Result<(), String>,
        staged: &Admit<'_>,
    ) -> Result<(tempfile::TempDir, u64), Draw> {
        use std::os::unix::fs::PermissionsExt;
        if !names_one_release(&offer.release) {
            return Err(Draw::Gap(format!(
                "no-offer: {} named a release that is not one CID token",
                offer.device
            )));
        }
        // Concurrent prep and the detached arrival worker must never remove each other's bytes.
        std::fs::create_dir_all(incoming)
            .map_err(|e| Draw::Gap(format!("local-store: {}: {e}", incoming.display())))?;
        let staging = tempfile::Builder::new()
            .prefix("sibling-")
            .tempdir_in(incoming)
            .map_err(|e| Draw::Gap(format!("local-store: {}: {e}", incoming.display())))?;
        let dir = staging.path();
        let mut received_bytes = 0;
        for (bin, output) in &offer.outputs {
            let dest = dir.join(bin);
            fetch(output, &dest).map_err(Draw::Gap)?;
            std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| Draw::Gap(format!("local-store: {}: {e}", dest.display())))?;
        }
        let fetched = store.release_cid_of(dir).map_err(Draw::Refused)?;
        if fetched != offer.release {
            return Err(mismatch(offer, commit, &fetched));
        }
        for bin in offer.outputs.keys() {
            let path = dir.join(bin);
            let bytes = std::fs::read(&path)
                .map_err(|e| Draw::Gap(format!("local-store: {}: {e}", path.display())))?;
            received_bytes += bytes.len() as u64;
            staged(bin, &bytes).map_err(|why| {
                Draw::Gap(format!(
                    "statement-understated: {bin} of release {} from {}: what its drawn \
                     bytes require, re-extracted here before running either, is unmet: \
                     {why}; nothing was ingested",
                    offer.release, offer.device
                ))
            })?;
        }
        Ok((staging, received_bytes))
    }

    #[cfg(feature = "peer")]
    fn mismatch(offer: &Offer, commit: &str, made: &str) -> Draw {
        Draw::Refused(refused(
            "sibling-release-mismatch",
            format!(
                "{} offered release {} for {commit}; the drawn bytes make {made}",
                offer.device, offer.release
            ),
        ))
    }

    /// [`stage`] `offer`, then run what it brought and ingest it as the sibling's.
    #[cfg(feature = "peer")]
    pub(crate) fn take(
        store: &Store,
        repo: &Path,
        commit: &str,
        incoming: &Path,
        offer: &Offer,
        fetch: &dyn Fn(&str, &Path) -> Result<(), String>,
        staged: &Admit<'_>,
    ) -> Result<Value, Draw> {
        let Some(primary) = offer.bins.first() else {
            return Err(Draw::Gap("no-offer: the tool declares no bin".into()));
        };
        let started = std::time::Instant::now();
        let (staging, received_bytes) = stage(store, commit, incoming, offer, fetch, staged)?;
        let dir = staging.path();
        // Row 29.2: before ingest executes either bin, the staged epr runs its own bundled C.
        // A signal death (an instruction this CPU lacks), a timeout or any non-zero exit (a
        // release from before the exercise has no such verb) leaves nothing ingested.
        // The exercise is a verb of epr's own; any other tool is run first by ingest.
        let program = dir.join(primary);
        if primary == "epr" {
            crate::exercise::judge(&program, crate::exercise::TIMEOUT).map_err(|verdict| {
                Draw::Gap(format!(
                    "exercise-failed: {primary} of release {} from {}: the staged bytes' \
                     {verdict}; nothing was ingested; cure: {ISA_C_CURE}",
                    offer.release, offer.device
                ))
            })?;
        }
        let release = store
            .ingest(
                &program,
                &super::IngestOptions {
                    repo: Some(repo.into()),
                    source_commit: Some(commit.into()),
                    gate_run: Some(format!("sibling:{}", offer.device)),
                    tree_clean: Some(true),
                    closure: false,
                    payload_formats: offer
                        .requires
                        .get("epr")
                        .and_then(|statement| statement.payload_formats.clone()),
                },
            )
            // The bytes made the release the sibling named and this device's store still
            // would not take them (a sibling of another architecture cannot be probed here).
            // Nothing was ingested, so the follow may build.
            .map_err(|refusal| {
                Draw::Gap(format!(
                    "store-refused: {}: {}",
                    refusal.kind, refusal.detail
                ))
            })?;
        if release.cid != offer.release {
            return Err(mismatch(offer, commit, &release.cid));
        }
        let gate_run = release.provenance.gate_run;
        let seconds = started.elapsed().as_secs_f64();
        eprintln!(
            "follow: drew {} release {} from {} in {seconds:.1} s",
            store.tool(),
            offer.release,
            offer.device
        );
        Ok(serde_json::json!({
            "device": offer.device,
            "release": offer.release,
            "outputs": offer.outputs,
            "peerBytes": received_bytes,
            "gateRun": gate_run,
            "seconds": seconds,
        }))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn follow_build_role_reads_declared_roles_and_unknown_builds_with_a_warning() {
        assert_eq!(
            build_role_from_bytes(
                br#"{"version":1,"role":"builder","until":"2999-01-01T00:00:00Z"}"#
            ),
            LocalBuildRole::Builder
        );
        assert_eq!(
            build_role_from_bytes(br#"{"version":1,"role":"carrier"}"#),
            LocalBuildRole::Other("carrier".into())
        );
        assert_eq!(
            build_role_from_bytes(
                br#"{"version":1,"role":"builder","until":"2000-01-01T00:00:00Z"}"#
            ),
            LocalBuildRole::Unknown("builder expired 2000-01-01T00:00:00Z".into())
        );
        for unreadable in [
            br#"{"version":1,"role":"builder"}"#.as_slice(),
            br#"{"version":2,"role":"neither"}"#,
            br#"{"version":1,"role":"neither","extra":true}"#,
            b"not json",
        ] {
            assert!(
                matches!(build_role_from_bytes(unreadable), LocalBuildRole::Unknown(reason) if reason.starts_with("unreadable: ")),
                "{}",
                String::from_utf8_lossy(unreadable)
            );
        }
    }

    /// Whatever `device-offer.json` holds (nothing, garbage, a future version, a valid offer), the
    /// role `bin follow` reads is exactly the role it reads without that file.
    #[test]
    fn the_offer_file_never_changes_whether_this_device_builds() {
        let roles: [Option<&[u8]>; 6] = [
            None,
            Some(br#"{"version":1,"role":"builder","until":"2999-01-01T00:00:00Z"}"#),
            Some(br#"{"version":1,"role":"carrier"}"#),
            Some(br#"{"version":1,"role":"neither"}"#),
            Some(br#"{"version":2,"role":"neither"}"#),
            Some(b"not json"),
        ];
        let offers: [&[u8]; 5] = [
            b"garbage",
            br#"{"version":2,"sharePerMille":500}"#,
            br#"{"version":1,"sharePerMille":500,"availability":"always-on"}"#,
            br#"{"version":1,"sharePerMille":5000}"#,
            b"",
        ];
        for role in roles {
            let dir = tempfile::tempdir().unwrap();
            if let Some(bytes) = role {
                std::fs::write(crate::device::build_role_path(dir.path()), bytes).unwrap();
            }
            let without = build_role_in(dir.path());
            for offer in offers {
                std::fs::write(dir.path().join("device-offer.json"), offer).unwrap();
                assert_eq!(
                    build_role_in(dir.path()),
                    without,
                    "role {:?} with offer {:?}",
                    role.map(String::from_utf8_lossy),
                    String::from_utf8_lossy(offer)
                );
            }
        }
    }

    #[cfg(feature = "peer")]
    #[test]
    fn follow_refusal_names_the_sibling_devices_whose_offers_answered() {
        assert_eq!(sibling::draw_from(&[]), "a builder device");
        assert_eq!(
            sibling::draw_from(&["did:key:z6MkA".into()]),
            "did:key:z6MkA"
        );
        assert_eq!(
            sibling::draw_from(&["did:key:z6MkA".into(), "did:key:z6MkB".into()]),
            "did:key:z6MkA, did:key:z6MkB"
        );
        assert_eq!(sibling::fallback_source("ark"), "a builder device");
        assert_eq!(sibling::fallback_source("brit"), "no sibling path for brit");
    }

    fn flags(values: &[&'static str]) -> BTreeSet<&'static str> {
        values.iter().copied().collect()
    }

    fn options(values: &[(&'static str, &'static str)]) -> BTreeMap<&'static str, &'static str> {
        values.iter().copied().collect()
    }

    #[test]
    fn status_labels_candidate_derivation_keys_unverified() {
        let annotation = json!({
            "keys": {"epr": "bafkr-input"},
            "coveredByRcid": false,
            "source": "producer"
        });
        let mut status = json!({
            "candidates": [{"annotations": {"derivationKeys": annotation.clone()}}]
        });
        label_status_derivation_keys_unverified(&mut status);
        assert!(status["candidates"][0]["annotations"]
            .get("derivationKeys")
            .is_none());
        assert_eq!(
            status["candidates"][0]["annotations"]["derivationKeysUnverified"],
            annotation
        );
    }

    #[test]
    fn ingest_rejects_derivation_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let registry = tmp.path().join("bin-tools.json");
        std::fs::write(
            &registry,
            json!({
                "version": 1,
                "tools": {"epr": {"bins": ["epr"], "aliases": {}}}
            })
            .to_string(),
        )
        .unwrap();
        let store = tmp.path().join("store");
        let args = [
            "ingest",
            "/unused/epr",
            "--tool",
            "epr",
            "--registry",
            registry.to_str().unwrap(),
            "--store",
            store.to_str().unwrap(),
            "--derivation-keys",
            r#"{"epr":"bafkr-input"}"#,
        ]
        .map(str::to_owned);
        let error = execute(&args).unwrap_err();
        assert_eq!(error.kind, "arguments");
        assert!(error.detail.contains("only valid with bin annotate"));
    }

    #[test]
    fn land_arguments_refuse_rebase_lineage_with_revert() {
        let error = land_transition(
            &flags(&["--rebase-lineage", "--revert"]),
            &options(&[("--reason", "history was rewritten")]),
            "bafk-current",
        )
        .unwrap_err();

        assert_eq!(error.kind, "arguments");
        assert!(error.detail.contains("mutually exclusive"));
    }

    #[test]
    fn land_arguments_refuse_rebase_lineage_without_prior() {
        let error = land_transition(
            &flags(&["--rebase-lineage"]),
            &options(&[("--reason", "history was rewritten")]),
            "none",
        )
        .unwrap_err();

        assert_eq!(error.kind, "arguments");
        assert!(error.detail.contains("--expect"));
    }

    #[test]
    fn land_arguments_refuse_rebase_lineage_without_reason() {
        let error = land_transition(&flags(&["--rebase-lineage"]), &options(&[]), "bafk-current")
            .unwrap_err();

        assert_eq!(error.kind, "arguments");
        assert!(error.detail.contains("--reason"));
    }

    #[test]
    fn land_arguments_build_rebase_lineage_transition() {
        assert_eq!(
            land_transition(
                &flags(&["--rebase-lineage"]),
                &options(&[("--reason", "history was rewritten")]),
                "bafk-current",
            )
            .unwrap(),
            Transition::RebaseLineage {
                reason: "history was rewritten".into()
            }
        );
    }

    #[test]
    fn successful_land_payload_format_trace_names_statement_and_store() {
        let release: Release = serde_json::from_value(json!({
            "cid": "bafk-release",
            "rcid": "bafk-release",
            "tool": "epr",
            "bins": {},
            "version": "fixture",
            "sourceCommit": "a".repeat(40),
            "treeClean": true,
            "gateRun": "fixture",
            "ingestedAt": "2026-11-26T00:00:00Z",
            "sources": [],
            "ring": "landed",
            "attestations": {},
            "payloadFormats": "blob-store-v1,directory-v1"
        }))
        .unwrap();

        assert_eq!(
            payload_formats_trace("epr", &release, Some("blob-store-v1")).as_deref(),
            Some("payload formats: blob-store-v1,directory-v1 ok (store: blob-store-v1)")
        );
    }

    fn device_manifest(root: &Path) -> ManifestStore {
        crate::device::declaration::store(Some(root.to_path_buf()), None, None).unwrap()
    }

    fn run_epr(store: &ManifestStore, name: &str, args: &[&str]) {
        store
            .act(ark_core::declaration::ManifestAct::Run {
                tool: "epr".into(),
                stop: false,
                launch: ark_core::declaration::RunLaunch {
                    name: Some(name.into()),
                    args: args.iter().map(|arg| (*arg).to_owned()).collect(),
                    ..Default::default()
                },
            })
            .unwrap();
    }

    #[test]
    fn landing_requires_peer_serving_only_when_the_head_declares_a_peer_process() {
        let tmp = tempfile::tempdir().unwrap();
        let store = device_manifest(tmp.path());
        assert_eq!(
            peer_serving_policy(Ok(device_manifest(tmp.path())), "epr"),
            PeerServing::Tolerated,
            "a head with no processes keeps the tolerance"
        );

        run_epr(&store, "flow-report", &["flow", "report", "scope"]);
        assert_eq!(
            peer_serving_policy(Ok(device_manifest(tmp.path())), "epr"),
            PeerServing::Tolerated,
            "an epr process that does not serve keeps the tolerance"
        );

        run_epr(&store, "peer", &["peer", "serve", "--listen", "0.0.0.0:0"]);
        assert_eq!(
            peer_serving_policy(Ok(device_manifest(tmp.path())), "epr"),
            PeerServing::Required
        );
        // The policy is per tool: brit's landing does not judge epr's peer process.
        assert_eq!(
            peer_serving_policy(Ok(device_manifest(tmp.path())), "brit"),
            PeerServing::Tolerated
        );
    }

    #[test]
    fn only_a_peer_serve_on_the_tools_own_channel_requires_peer_serving() {
        let tmp = tempfile::tempdir().unwrap();
        let base = device_manifest(tmp.path()).read().unwrap();
        let channel = |tool: &str| ark_core::ArtifactRef::Channel {
            channel_id: format!("bin:{tool}"),
        };
        let child = |artifact: ark_core::ArtifactRef, argv: &[&str]| ark_core::ChildSpec {
            name: "peer".into(),
            artifact,
            argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
            ..Default::default()
        };
        let declares = |spec: ark_core::ChildSpec| {
            let mut manifest = base.clone();
            manifest.processes = vec![spec];
            declares_peer_serve(&manifest, "epr")
        };

        assert!(declares(child(
            channel("epr"),
            &["{artifact}", "peer", "serve", "--root", "/r"]
        )));
        assert!(
            !declares(child(channel("brit"), &["{artifact}", "peer", "serve"])),
            "another tool's channel"
        );
        assert!(
            !declares(child(
                ark_core::ArtifactRef::Pinned {
                    cid: None,
                    sha256: "0".repeat(64),
                    bytes: None,
                },
                &["{artifact}", "peer", "serve"],
            )),
            "a pinned artifact does not follow the landed release"
        );
        assert!(
            !declares(child(
                channel("epr"),
                &["{artifact}", "peer", "serve", "--check"]
            )),
            "a check is not a daemon"
        );
        assert!(
            !declares(child(channel("epr"), &["peer", "serve"])),
            "`peer` at argv[0] is the program, not its first argument"
        );
    }

    #[test]
    fn an_unreadable_manifest_keeps_the_landing_tolerance() {
        let tmp = tempfile::tempdir().unwrap();
        let store = device_manifest(tmp.path());
        run_epr(&store, "peer", &["peer", "serve"]);
        std::fs::write(tmp.path().join("manifest/head"), b"not a head").unwrap();

        assert_eq!(
            peer_serving_policy(
                crate::device::declaration::store(Some(tmp.path().to_path_buf()), None, None),
                "epr"
            ),
            PeerServing::Tolerated
        );
        assert_eq!(
            peer_serving_policy(Err("no device key".into()), "epr"),
            PeerServing::Tolerated
        );
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_host_draws_from_a_sibling_first_only_without_a_pool_or_with_the_knob() {
        use sibling::path;
        let (first, why) = path("epr", false, None).unwrap();
        assert!(first);
        assert!(why.contains("resolves no cargo pool"), "{why}");
        let (first, why) = path("epr", true, Some("1")).unwrap();
        assert!(first);
        assert!(why.contains("EPR_FOLLOW_SIBLING=1"), "{why}");
        for knob in [None, Some("0"), Some("yes"), Some("")] {
            let (first, why) = path("epr", true, knob).unwrap();
            assert!(!first, "knob {knob:?} must not draw on a host that builds");
            assert!(why.starts_with("follow: building epr locally"), "{why}");
        }
        let (first, why) = path("ark", false, None).unwrap();
        assert!(first);
        assert!(
            why.starts_with("follow: drawing ark from a sibling"),
            "{why}"
        );
        assert_eq!(
            path("brit", false, Some("1")),
            None,
            "no sibling offers brit"
        );
    }

    #[cfg(feature = "peer")]
    pub(crate) fn row(
        device: &str,
        commit: &str,
        release: &str,
        bin: &str,
        at: &str,
    ) -> crate::peer::SiblingArtifact {
        crate::peer::SiblingArtifact {
            record: format!("record-{device}-{release}-{bin}-{at}"),
            key: "key".into(),
            method: None,
            input: None,
            family: None,
            requires: None,
            requires_doc: None,
            device: device.into(),
            output: format!("output-{release}-{bin}"),
            manifest: "manifest".into(),
            bytes: 1,
            commit: commit.into(),
            release: (!release.is_empty()).then(|| release.into()),
            release_bin: (!bin.is_empty()).then(|| bin.into()),
            agent_id: None,
            gaps: Vec::new(),
            isa_c: None,
            payload_formats: None,
            at: at.into(),
            head_seq: None,
        }
    }

    /// The store's own identity probe answers like an epr release (as the launcher tests do); git
    /// is git.
    #[cfg(feature = "peer")]
    struct Identity;
    #[cfg(feature = "peer")]
    impl bin_store::Runner for Identity {
        fn run(&self, spec: &bin_store::CommandSpec) -> Result<bin_store::CommandOutput, Refusal> {
            if spec.program == "git" {
                return bin_store::SystemRunner.run(spec);
            }
            Ok(bin_store::CommandOutput {
                success: true,
                stdout: json!({
                    "cid": bin_store::file_cid(Path::new(&spec.program))?,
                    "version": "fixture"
                })
                .to_string(),
                stderr: String::new(),
            })
        }
    }

    #[cfg(feature = "peer")]
    #[test]
    fn ingest_records_formats_from_stored_cid_when_the_source_path_is_replaced() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let registry: Registry = serde_json::from_value(json!({"version":1,"tools":{"epr":{
            "bins":["epr"],"aliases":{},"longRunning":[],
            "candidateEnv":{"epr":["EPR_BIN"]}}}}))
        .unwrap();
        let store = Store::new(temp.path().join("store/epr"), "epr", &registry)
            .unwrap()
            .with_runner(std::sync::Arc::new(Identity));
        let source = temp.path().join("published-epr");
        std::fs::write(&source, "#!/bin/sh\nprintf '[\"directory-v1\"]'\n").unwrap();
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o755)).unwrap();
        let copied_cid = bin_store::file_cid(&source).unwrap();

        let release = store
            .ingest_with_payload_formats(
                &source,
                &IngestOptions {
                    source_commit: Some("a".repeat(40)),
                    tree_clean: Some(true),
                    gate_run: Some("stored-payload-probe-test".into()),
                    ..Default::default()
                },
                |stored| {
                    std::fs::write(&source, "#!/bin/sh\nprintf '[\"blob-store-v1\"]'\n").unwrap();
                    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o755))
                        .unwrap();
                    assert_eq!(bin_store::file_cid(stored).unwrap(), copied_cid);
                    held_payload_formats("epr", stored)
                },
            )
            .unwrap();

        assert_eq!(release.cid, copied_cid);
        assert_eq!(release.extra["payloadFormats"], "directory-v1");
        assert_ne!(bin_store::file_cid(&source).unwrap(), copied_cid);
    }

    #[cfg(feature = "peer")]
    pub(crate) fn two_bin_store(root: &Path) -> Store {
        let registry: Registry = serde_json::from_value(json!({"version":1,"tools":{"epr":{
            "bins":["epr","bin-launch"],"aliases":{},"longRunning":[],
            "candidateEnv":{"epr":["EPR_BIN"]}}}}))
        .unwrap();
        Store::new(root.join("store/epr"), "epr", &registry)
            .unwrap()
            .with_runner(std::sync::Arc::new(Identity))
    }

    #[cfg(feature = "peer")]
    pub(crate) fn sibling_bins(dir: &Path, launcher: &str) {
        sibling_bins_with(dir, "#!/bin/sh\n# sibling epr\n", launcher);
    }

    /// A sibling's two bins, the epr one being `epr` (a script `doctor --exercise` runs).
    #[cfg(feature = "peer")]
    fn sibling_bins_with(dir: &Path, epr: &str, launcher: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir).unwrap();
        for (bin, body) in [("epr", epr), ("bin-launch", launcher)] {
            std::fs::write(dir.join(bin), body).unwrap();
            std::fs::set_permissions(dir.join(bin), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
    }

    #[cfg(feature = "peer")]
    fn offer_for(release: &str) -> sibling::Offer {
        sibling::Offer {
            device: "did:key:z6MkSibling".into(),
            release: release.into(),
            bins: sibling::BINS.map(str::to_owned).to_vec(),
            outputs: [("bin-launch", "out-launch"), ("epr", "out-epr")]
                .into_iter()
                .map(|(b, o)| (b.to_string(), o.to_string()))
                .collect(),
            requires: std::collections::BTreeMap::new(),
            at: "2026-11-17T07:00:00Z".into(),
        }
    }

    /// A requirement document asking for glibc at least `min`, as `put` would record it: the
    /// `env:requires` CID and the inline `env:requires-doc` slot value.
    #[cfg(feature = "peer")]
    pub(crate) fn glibc_at_least(min: &[u32]) -> sibling::Stated {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        use host_contract::{names::axis, AxisId, Clause, ClauseSource, Predicate, Requires};
        // As `put` records it: arch and os always (admission demands both), then the floor.
        let mut requires = Requires::default();
        for (name, predicate) in [
            (axis::ARCH, Predicate::Equal("x86_64".into())),
            (axis::OS, Predicate::Equal("linux".into())),
            (
                axis::ABI_LIBC,
                Predicate::AtLeast(host_contract::Version {
                    line: "glibc".into(),
                    components: min.to_vec(),
                }),
            ),
        ] {
            requires
                .insert(Clause {
                    axis: AxisId(name.into()),
                    predicate,
                    source: ClauseSource::Extracted,
                    narrowing: None,
                })
                .unwrap();
        }
        let bytes = serde_json::to_vec(&requires).unwrap();
        sibling::Stated {
            cid: Some(eprfs_core::BlobCid::compute_bytes(&bytes).to_string()),
            doc: Some(URL_SAFE_NO_PAD.encode(&bytes)),
            gaps: Vec::new(),
            // As a producer that checked its C at the x86_64 baseline records it.
            isa_c: Some("x86-64".into()),
            payload_formats: None,
        }
    }

    /// An x86_64 Linux host that observed nothing else.
    #[cfg(feature = "peer")]
    fn linux_host() -> host_contract::Provides {
        use host_contract::{names::axis, AxisId, AxisValue, Provides};
        let mut host = Provides::default();
        host.observe(
            AxisId(axis::ARCH.into()),
            AxisValue::Scalar("x86_64".into()),
        );
        host.observe(AxisId(axis::OS.into()), AxisValue::Scalar("linux".into()));
        host
    }

    /// An x86_64 Linux host that observed glibc `version`.
    #[cfg(feature = "peer")]
    pub(crate) fn host_with_glibc(version: &[u32]) -> host_contract::Provides {
        use host_contract::{names::axis, AxisId, AxisValue, Version};
        let mut host = linux_host();
        host.observe(
            AxisId(axis::ABI_LIBC.into()),
            AxisValue::Version(Version {
                line: "glibc".into(),
                components: version.to_vec(),
            }),
        );
        host
    }

    /// `offer` with every bin stating `stated`.
    #[cfg(feature = "peer")]
    fn stating(mut offer: sibling::Offer, stated: &sibling::Stated) -> sibling::Offer {
        offer.requires = sibling::BINS
            .iter()
            .map(|bin| ((*bin).to_owned(), stated.clone()))
            .collect();
        offer
    }

    #[cfg(feature = "peer")]
    fn opening(mut offer: sibling::Offer, formats: Option<&str>) -> sibling::Offer {
        offer
            .requires
            .get_mut("epr")
            .expect("the fixture states epr requirements")
            .payload_formats = formats.map(str::to_owned);
        offer
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_release_opening_both_payload_formats_admits_each_existing_store() {
        let offer = opening(
            stating(offer_for("R1"), &glibc_at_least(&[2, 17])),
            Some("blob-store-v1,directory-v1"),
        );
        for format in [
            crate::payload::PayloadFormat::BlobStoreV1,
            crate::payload::PayloadFormat::DirectoryV1,
        ] {
            assert_eq!(sibling::payload_store_admits(&offer, Some(format)), Ok(()));
        }
    }

    #[cfg(feature = "peer")]
    #[test]
    fn directory_only_and_legacy_releases_refuse_a_blob_store_but_admit_directory() {
        for stated in [Some("directory-v1"), None] {
            let offer = opening(stating(offer_for("R1"), &glibc_at_least(&[2, 17])), stated);
            assert_eq!(
                sibling::payload_store_admits(
                    &offer,
                    Some(crate::payload::PayloadFormat::DirectoryV1)
                ),
                Ok(())
            );
            assert_eq!(
                sibling::payload_store_admits(
                    &offer,
                    Some(crate::payload::PayloadFormat::BlobStoreV1)
                ),
                Err(
                    "refused: release opens directory-v1; this device's payload store is \
                     blob-store-v1"
                        .into()
                )
            );
        }
    }

    #[cfg(all(feature = "peer", not(feature = "blob-store")))]
    #[test]
    // The eprfs gate's `nofeature` step runs every `no_blob_store_build_` test in a build without
    // blob-store; its main test step builds with the feature, where this case cannot arise.
    fn no_blob_store_build_reads_a_blob_store_marker_for_release_admission() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("payload");
        crate::payload::select_format(&root, crate::payload::PayloadFormat::BlobStoreV1).unwrap();
        let device_format = crate::payload::existing_format(&root).unwrap();
        assert_eq!(
            device_format,
            Some(crate::payload::PayloadFormat::BlobStoreV1),
            "reading the marker name must not require linking its backend"
        );

        let blob_release = opening(
            stating(offer_for("R1"), &glibc_at_least(&[2, 17])),
            Some("blob-store-v1"),
        );
        assert_eq!(
            sibling::payload_store_admits(&blob_release, device_format),
            Ok(())
        );

        let directory_release = opening(
            stating(offer_for("R2"), &glibc_at_least(&[2, 17])),
            Some("directory-v1"),
        );
        assert_eq!(
            sibling::payload_store_admits(&directory_release, device_format),
            Err(
                "refused: release opens directory-v1; this device's payload store is blob-store-v1"
                    .into()
            )
        );
    }

    #[cfg(feature = "peer")]
    #[test]
    fn blob_store_only_release_refuses_a_directory_store_and_names_both() {
        let offer = opening(
            stating(offer_for("R1"), &glibc_at_least(&[2, 17])),
            Some("blob-store-v1"),
        );
        assert_eq!(
            sibling::payload_store_admits(&offer, Some(crate::payload::PayloadFormat::DirectoryV1)),
            Err(
                "refused: release opens blob-store-v1; this device's payload store is directory-v1"
                    .into()
            )
        );
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_device_with_no_payload_store_admits_any_release_format_statement() {
        let offer = opening(
            stating(offer_for("R1"), &glibc_at_least(&[2, 17])),
            Some("directory-v1"),
        );
        assert_eq!(sibling::payload_store_admits(&offer, None), Ok(()));
    }

    #[cfg(feature = "peer")]
    #[test]
    fn an_offer_whose_statement_this_host_cannot_meet_is_refused_before_any_fetch() {
        // Row 12 probe: shem's epr needs glibc 2.39; a host on 2.31 fetches nothing.
        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let landed = tmp.path().join("sibling");
        sibling_bins(&landed, "#!/bin/sh\n# sibling launcher\n");
        let release = store.release_cid_of(&landed).unwrap();
        let commit = "e".repeat(40);
        let incoming = tmp.path().join("incoming");
        let offer = stating(offer_for(&release), &glibc_at_least(&[2, 39]));
        let fetched = std::cell::Cell::new(0);
        let old = host_with_glibc(&[2, 31]);
        let result = sibling::draw_offer(
            &store,
            tmp.path(),
            &commit,
            &incoming,
            &offer,
            &|_, document| sibling::admit_on(&old, document),
            &|_, _| {
                fetched.set(fetched.get() + 1);
                Err("must not fetch".into())
            },
        );
        match result {
            Err(sibling::Draw::Gap(gap)) => {
                assert!(gap.starts_with("requirement-unmet: "), "{gap}");
                assert!(
                    gap.contains("abi.libc"),
                    "names the failed requirement: {gap}"
                );
                assert!(gap.contains(&release), "{gap}");
            }
            Err(sibling::Draw::Refused(r)) => panic!("a gap, not a refusal: {}", r.detail),
            Ok(value) => panic!("an offer this host cannot run was taken: {value}"),
        }
        assert_eq!(fetched.get(), 0, "nothing is fetched");
        assert!(!store.holds_verified_for(&commit));
        assert!(!incoming.exists(), "nothing is staged");

        // The same statement on a host that meets it is drawn and ingested.
        let new = host_with_glibc(&[2, 40]);
        let serve = serving(&landed);
        let drawn = match sibling::draw_offer(
            &store,
            tmp.path(),
            &commit,
            &incoming,
            &offer,
            &|_, document| sibling::admit_on(&new, document),
            &|output, dest| {
                fetched.set(fetched.get() + 1);
                serve(output, dest)
            },
        ) {
            Ok(value) => value,
            Err(sibling::Draw::Gap(gap)) => panic!("gap: {gap}"),
            Err(sibling::Draw::Refused(r)) => panic!("refused {}: {}", r.kind, r.detail),
        };
        assert_eq!(drawn["release"], release);
        assert_eq!(fetched.get(), 2, "both bins are fetched once admitted");
        assert!(store.holds_verified_for(&commit));
    }

    #[cfg(feature = "peer")]
    #[test]
    fn an_offer_whose_statement_did_not_cross_or_does_not_verify_is_not_fetched() {
        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let incoming = tmp.path().join("incoming");
        let host = host_with_glibc(&[2, 99]);
        let good = glibc_at_least(&[2, 17]);
        let other = glibc_at_least(&[2, 18]);
        let cases = [
            (
                sibling::Stated::default(),
                "unmeasured-requirement: ",
                "records no env:requires",
            ),
            (
                sibling::Stated {
                    cid: good.cid.clone(),
                    doc: None,
                    gaps: Vec::new(),
                    isa_c: good.isa_c.clone(),
                    payload_formats: good.payload_formats.clone(),
                },
                "unmeasured-requirement: ",
                "offer predates requires-doc",
            ),
            (
                // A document that makes another CID than the one its Produce named.
                sibling::Stated {
                    cid: good.cid.clone(),
                    doc: other.doc.clone(),
                    gaps: Vec::new(),
                    isa_c: good.isa_c.clone(),
                    payload_formats: good.payload_formats.clone(),
                },
                "unverifiable-requirement: ",
                "not the env:requires",
            ),
            (
                sibling::Stated {
                    cid: good.cid.clone(),
                    doc: Some("not base64!".into()),
                    gaps: Vec::new(),
                    isa_c: good.isa_c.clone(),
                    payload_formats: good.payload_formats.clone(),
                },
                "unverifiable-requirement: ",
                "base64url",
            ),
        ];
        for (stated, kind, why) in cases {
            let offer = stating(offer_for("R1"), &stated);
            let fetched = std::cell::Cell::new(0);
            match sibling::draw_offer(
                &store,
                tmp.path(),
                &"f".repeat(40),
                &incoming,
                &offer,
                &|_, document| sibling::admit_on(&host, document),
                &|_, _| {
                    fetched.set(fetched.get() + 1);
                    Err("must not fetch".into())
                },
            ) {
                Err(sibling::Draw::Gap(gap)) => {
                    assert!(
                        gap.starts_with(kind) && gap.contains(why),
                        "{stated:?}: {gap}"
                    );
                }
                Err(sibling::Draw::Refused(r)) => panic!("{stated:?}: refused {}", r.detail),
                Ok(value) => panic!("{stated:?}: taken {value}"),
            }
            assert_eq!(fetched.get(), 0, "{stated:?}: nothing is fetched");
        }
        // One bin stating its need is not enough: every bin must.
        let mut half = stating(offer_for("R1"), &good);
        half.requires.remove("bin-launch");
        let gap =
            sibling::admissible(&half, None, &|_, d| sibling::admit_on(&host, d)).unwrap_err();
        assert!(
            gap.contains("bin-launch") && gap.contains("records no env:requires"),
            "{gap}"
        );
        assert_eq!(
            sibling::admissible(&stating(offer_for("R1"), &good), None, &|_, d| {
                sibling::admit_on(&host, d)
            }),
            Ok(())
        );
    }

    #[cfg(feature = "peer")]
    #[test]
    fn an_unobserved_axis_is_refused_not_assumed() {
        // A host that did not observe glibc cannot claim to meet a glibc floor.
        let document = {
            use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
            URL_SAFE_NO_PAD
                .decode(glibc_at_least(&[2, 17]).doc.unwrap())
                .unwrap()
        };
        let unmet = sibling::admit_on(&linux_host(), &document).unwrap_err();
        assert!(unmet.contains("abi.libc"), "{unmet}");
        assert!(
            !unmet.contains("\"arch\"") && !unmet.contains("\"os\""),
            "only glibc fails: {unmet}"
        );
        // A statement missing an axis admission demands names it.
        let bare = br#"[]"#;
        let missing = sibling::admit_on(&host_with_glibc(&[2, 40]), bare).unwrap_err();
        assert!(
            missing.contains("\"arch\" missing-requirement"),
            "{missing}"
        );
        assert!(sibling::admit_on(&host_with_glibc(&[2, 17]), &document).is_ok());
    }

    /// Serves `dir`'s bins by output CID, as a sibling's daemon would.
    #[cfg(feature = "peer")]
    fn serving(dir: &Path) -> impl Fn(&str, &Path) -> Result<(), String> + '_ {
        move |output: &str, dest: &Path| {
            let bin = if output == "out-epr" {
                "epr"
            } else {
                "bin-launch"
            };
            std::fs::copy(dir.join(bin), dest)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_drawn_release_that_makes_its_promised_cid_is_ingested_as_the_siblings() {
        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let landed = tmp.path().join("sibling");
        sibling_bins(&landed, "#!/bin/sh\n# sibling launcher\n");
        let release = store.release_cid_of(&landed).unwrap();
        let commit = "c".repeat(40);
        let incoming = tmp.path().join("incoming");
        assert!(!store.holds_verified_for(&commit));
        let serve = serving(&landed);
        let drawn = match sibling::take(
            &store,
            tmp.path(),
            &commit,
            &incoming,
            &offer_for(&release),
            &serve,
            &|_, _| Ok(()),
        ) {
            Ok(value) => value,
            Err(sibling::Draw::Gap(gap)) => panic!("gap: {gap}"),
            Err(sibling::Draw::Refused(r)) => panic!("refused {}: {}", r.kind, r.detail),
        };
        assert_eq!(drawn["release"], release);
        assert_eq!(drawn["gateRun"], "sibling:did:key:z6MkSibling");
        let record: Value = serde_json::from_slice(
            &std::fs::read(
                tmp.path()
                    .join("store/epr")
                    .join(&release)
                    .join("record.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(
            record.get("annotations").is_none(),
            "a sibling draw does not infer producer keys"
        );
        // The predicate `follow` and `bootstrap` land by without building.
        assert!(store.holds_verified_for(&commit));
        assert!(
            !incoming.join(format!("sibling-{release}")).exists(),
            "the draw leaves nothing in incoming"
        );
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_drawn_release_whose_bytes_make_another_cid_is_refused_and_nothing_is_ingested() {
        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let landed = tmp.path().join("sibling");
        sibling_bins(&landed, "#!/bin/sh\n# sibling launcher\n");
        let promised = store.release_cid_of(&landed).unwrap();
        let tampered = tmp.path().join("tampered");
        sibling_bins(&tampered, "#!/bin/sh\n# not the launcher it landed\n");
        let commit = "d".repeat(40);
        let incoming = tmp.path().join("incoming");
        let serve = serving(&tampered);
        match sibling::take(
            &store,
            tmp.path(),
            &commit,
            &incoming,
            &offer_for(&promised),
            &serve,
            &|_, _| Ok(()),
        ) {
            Err(sibling::Draw::Refused(refusal)) => {
                assert_eq!(refusal.kind, "sibling-release-mismatch");
                assert!(refusal.detail.contains(&promised), "{}", refusal.detail);
            }
            Err(sibling::Draw::Gap(gap)) => panic!("a mismatch is a refusal, not a gap: {gap}"),
            Ok(value) => panic!("tampered bytes were taken: {value}"),
        }
        assert!(!store.holds_verified_for(&commit), "nothing is ingested");
        let made = store.release_cid_of(&tampered).unwrap();
        assert!(!store.verified(&made) && !store.verified(&promised));
        assert!(!incoming.join(format!("sibling-{promised}")).exists());
    }

    #[cfg(feature = "peer")]
    #[test]
    fn the_offer_is_the_newest_complete_release_a_sibling_stamped_for_the_commit() {
        use sibling::select;
        const ME: &str = "did:key:me";
        const A: &str = "did:key:a";
        const B: &str = "did:key:b";
        const HEAD: &str = "c0ffee";
        let t1 = "2026-11-17T01:00:00Z";
        let t2 = "2026-11-17T02:00:00Z";
        let t3 = "2026-11-17T03:00:00Z";
        let rows = vec![
            // A's complete release R1 at HEAD.
            row(A, HEAD, "R1", "epr", t1),
            row(A, HEAD, "R1", "bin-launch", t1),
            // B's newer release R2 lacks its launcher: not an offer.
            row(B, HEAD, "R2", "epr", t3),
            // My own newest release is never an offer.
            row(ME, HEAD, "R3", "epr", t3),
            row(ME, HEAD, "R3", "bin-launch", t3),
            // Another commit, and an unstamped Produce, are not offers for HEAD.
            row(A, "other", "R4", "epr", t3),
            row(A, "other", "R4", "bin-launch", t3),
            row(A, HEAD, "", "", t3),
        ];
        let offer = select(&rows, ME, HEAD).expect("R1 is complete");
        assert_eq!((offer.device.as_str(), offer.release.as_str()), (A, "R1"));
        assert_eq!(offer.outputs["epr"], "output-R1-epr");
        assert_eq!(offer.outputs["bin-launch"], "output-R1-bin-launch");

        // Once B completes R2 later, the newest complete release wins.
        let mut more = rows.clone();
        more.push(row(B, HEAD, "R2", "bin-launch", t2));
        let offer = select(&more, ME, HEAD).unwrap();
        assert_eq!((offer.device.as_str(), offer.release.as_str()), (B, "R2"));

        // A later record of the same bin stands (flow order).
        let mut relabelled = rows.clone();
        let mut later = row(A, HEAD, "R1", "epr", t2);
        later.output = "output-R1-epr-again".into();
        later.requires = Some("req-cid".into());
        later.requires_doc = Some("req-doc".into());
        relabelled.push(later);
        let offer = select(&relabelled, ME, HEAD).unwrap();
        assert_eq!(offer.outputs["epr"], "output-R1-epr-again");
        // The statement travels with the output it was recorded beside.
        assert_eq!(
            offer.requires["epr"],
            sibling::Stated {
                cid: Some("req-cid".into()),
                doc: Some("req-doc".into()),
                gaps: Vec::new(),
                isa_c: None,
                payload_formats: None,
            }
        );
        assert_eq!(offer.requires["bin-launch"], sibling::Stated::default());

        assert_eq!(
            select(&rows, ME, "unknown"),
            None,
            "nothing for another commit"
        );
        assert_eq!(
            select(&rows[2..3], ME, HEAD),
            None,
            "an incomplete release is no offer"
        );

        // A release is a directory name under `incoming`: one that could leave it is no offer.
        for escaping in ["a/../../x", "..", "R1/x", "R 1", "R1\u{0}"] {
            let rows = vec![
                row(A, HEAD, escaping, "epr", t1),
                row(A, HEAD, escaping, "bin-launch", t1),
            ];
            assert_eq!(select(&rows, ME, HEAD), None, "{escaping:?} is no offer");
            assert!(!sibling::names_one_release(escaping));
        }
        assert!(sibling::names_one_release("bafyreiabc234"));
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_recorded_gap_on_a_requirement_axis_leaves_the_offer_undrawn() {
        // Finding 1: an honest producer whose ISA decode was partial says so in env:gaps and
        // records no ISA clause. A host meeting every remaining clause must still not fetch.
        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let host = host_with_glibc(&[2, 99]);
        let mut stated = glibc_at_least(&[2, 17]);
        stated.gaps = vec![
            "build-inputs.build-scripts".into(),
            "isa.x86.partial-decode".into(),
        ];
        let offer = stating(offer_for("R1"), &stated);
        let fetched = std::cell::Cell::new(0);
        match sibling::draw_offer(
            &store,
            tmp.path(),
            &"a".repeat(40),
            &tmp.path().join("incoming"),
            &offer,
            &|_, document| sibling::admit_on(&host, document),
            &|_, _| {
                fetched.set(fetched.get() + 1);
                Err("must not fetch".into())
            },
        ) {
            Err(sibling::Draw::Gap(gap)) => {
                assert!(gap.starts_with("unmeasured-requirement: "), "{gap}");
                assert!(gap.contains("isa.x86.partial-decode"), "{gap}");
                assert!(gap.contains("isa.x86 requirement is unmeasured"), "{gap}");
            }
            Err(sibling::Draw::Refused(r)) => panic!("a gap, not a refusal: {}", r.detail),
            Ok(value) => panic!("a partial statement was drawn: {value}"),
        }
        assert_eq!(fetched.get(), 0, "nothing is fetched");
        // A gap about how the output was built, not what it needs, does not block the draw.
        let mut reach_only = glibc_at_least(&[2, 17]);
        reach_only.gaps = vec!["build-inputs.build-scripts".into()];
        assert_eq!(
            sibling::admissible(&stating(offer_for("R1"), &reach_only), None, &|_, d| {
                sibling::admit_on(&host, d)
            }),
            Ok(())
        );
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_newer_offer_this_host_cannot_run_does_not_hide_an_older_one_it_can() {
        // Finding 3: the newest complete offer is judged first, but its refusal is not the end.
        const ME: &str = "did:key:me";
        const A: &str = "did:key:a";
        const B: &str = "did:key:b";
        const HEAD: &str = "c0ffee";
        let mut rows = vec![
            row(A, HEAD, "OLD", "epr", "2026-11-17T01:00:00Z"),
            row(A, HEAD, "OLD", "bin-launch", "2026-11-17T01:00:00Z"),
            row(B, HEAD, "NEW", "epr", "2026-11-17T02:00:00Z"),
            row(B, HEAD, "NEW", "bin-launch", "2026-11-17T02:00:00Z"),
        ];
        let compatible = glibc_at_least(&[2, 17]);
        let too_new = glibc_at_least(&[2, 39]);
        for row in &mut rows {
            let stated = if row.release.as_deref() == Some("OLD") {
                &compatible
            } else {
                &too_new
            };
            row.requires.clone_from(&stated.cid);
            row.requires_doc.clone_from(&stated.doc);
            row.isa_c.clone_from(&stated.isa_c);
        }
        let offers = sibling::offers(&rows, ME, HEAD, &sibling::BINS);
        assert_eq!(
            offers
                .iter()
                .map(|o| o.release.as_str())
                .collect::<Vec<_>>(),
            ["NEW", "OLD"],
            "newest first"
        );

        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let landed = tmp.path().join("sibling");
        sibling_bins(&landed, "#!/bin/sh\n# sibling launcher\n");
        let release = store.release_cid_of(&landed).unwrap();
        // OLD is the release whose bytes the fixture serves.
        let mut offers = offers;
        offers[1].release.clone_from(&release);
        offers[1].outputs = offer_for(&release).outputs;
        let host = host_with_glibc(&[2, 31]);
        let serve = serving(&landed);
        let fetched = std::cell::RefCell::new(Vec::new());
        let commit = "b".repeat(40);
        let drawn = match sibling::draw_first(
            &store,
            tmp.path(),
            &commit,
            &tmp.path().join("incoming"),
            &offers,
            &sibling::Judges {
                payload_format: None,
                admit: &|_, document| sibling::admit_on(&host, document),
                fetch: &|output, dest| {
                    fetched.borrow_mut().push(output.to_string());
                    serve(output, dest)
                },
                staged: &|_, _| Ok(()),
            },
        ) {
            Ok(value) => value,
            Err(sibling::Draw::Gap(gap)) => panic!("gap: {gap}"),
            Err(sibling::Draw::Refused(r)) => panic!("refused {}: {}", r.kind, r.detail),
        };
        assert_eq!(drawn["release"], release);
        assert_eq!(drawn["device"], A);
        assert_eq!(
            fetched.borrow().len(),
            2,
            "only the admitted offer's two bins are fetched: {:?}",
            fetched.borrow()
        );

        // With nothing admissible, the gap starts with the newest offer's and names the rest.
        let ancient = host_with_glibc(&[2, 12]);
        match sibling::draw_first(
            &store,
            tmp.path(),
            &"9".repeat(40),
            &tmp.path().join("incoming"),
            &offers,
            &sibling::Judges {
                payload_format: None,
                admit: &|_, document| sibling::admit_on(&ancient, document),
                fetch: &|_, _| Err("must not fetch".into()),
                staged: &|_, _| panic!("nothing is staged"),
            },
        ) {
            Err(sibling::Draw::Gap(gap)) => {
                assert!(gap.starts_with("requirement-unmet: "), "{gap}");
                assert!(gap.contains("of release NEW"), "{gap}");
                assert!(gap.contains("and 1 older offer(s)"), "{gap}");
                assert!(gap.contains(&release), "{gap}");
            }
            Err(sibling::Draw::Refused(r)) => panic!("refused {}", r.detail),
            Ok(value) => panic!("taken {value}"),
        }
    }

    #[cfg(feature = "peer")]
    #[test]
    fn staged_bytes_whose_own_requirement_is_unmet_are_never_ingested_or_run() {
        // The residual's cheap half: a statement that admits the offer does not excuse bytes
        // that need more. The staged judge sees each drawn bin's bytes before ingest executes
        // either one, and its refusal leaves nothing in the store.
        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let landed = tmp.path().join("sibling");
        sibling_bins(&landed, "#!/bin/sh\n# sibling launcher\n");
        let release = store.release_cid_of(&landed).unwrap();
        let commit = "7".repeat(40);
        let incoming = tmp.path().join("incoming");
        let serve = serving(&landed);
        let judged = std::cell::RefCell::new(Vec::new());
        let result = sibling::take(
            &store,
            tmp.path(),
            &commit,
            &incoming,
            &offer_for(&release),
            &serve,
            &|bin, bytes| {
                judged.borrow_mut().push((bin.to_string(), bytes.len()));
                if bin == "epr" {
                    Err("isa.x86 missing-feature avx512f".into())
                } else {
                    Ok(())
                }
            },
        );
        match result {
            Err(sibling::Draw::Gap(gap)) => {
                assert!(gap.starts_with("statement-understated: epr "), "{gap}");
                assert!(gap.contains("avx512f"), "{gap}");
                assert!(gap.contains("nothing was ingested"), "{gap}");
            }
            Err(sibling::Draw::Refused(r)) => panic!("a gap, not a refusal: {}", r.detail),
            Ok(value) => panic!("understated bytes were taken: {value}"),
        }
        // The launcher (first in name order) and epr were each judged on their full bytes.
        let judged = judged.into_inner();
        assert_eq!(judged[0].0, "bin-launch");
        assert_eq!(judged[1].0, "epr");
        assert_eq!(
            judged[1].1,
            std::fs::metadata(landed.join("epr")).unwrap().len() as usize
        );
        assert!(!store.holds_verified_for(&commit), "nothing is ingested");
        assert!(!incoming.join(format!("sibling-{release}")).exists());
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_gap_names_an_axis_only_when_it_is_that_axis_or_under_it() {
        for (gap, axis) in [
            ("isa.x86.partial-decode", Some("isa.x86")),
            ("abi.libc", Some("abi.libc")),
            ("lib.unresolved", Some("lib")),
            ("library", None),
            ("build-inputs.build-scripts", None),
            ("isa.x86x", None),
            // A gap in the observation beside a declared requirement leaves it measured.
            ("isa.x86.observed.partial-decode", None),
        ] {
            assert_eq!(sibling::unmeasured_axis_for_test(gap), axis, "{gap}");
        }
    }

    #[cfg(feature = "peer")]
    #[test]
    fn an_offer_without_this_devices_c_baseline_is_refused_before_any_fetch() {
        // Row 29.2: shem drew a release whose bundled C needed x86-64-v3. A statement that
        // admits on every clause still does not vouch for the C; only the producer's checked
        // `env:isa-c` does, and only when it is the baseline this epr knows for its target.
        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let host = host_with_glibc(&[2, 99]);
        for (marker, why) in [
            (None, "records no env:isa-c"),
            (Some("x86-64-v3"), "records env:isa-c=x86-64-v3, not x86-64"),
            (Some("x86-64-v2"), "records env:isa-c=x86-64-v2, not x86-64"),
            (Some(""), "records env:isa-c=, not x86-64"),
        ] {
            let mut stated = glibc_at_least(&[2, 17]);
            stated.isa_c = marker.map(str::to_owned);
            let offer = stating(offer_for("R1"), &stated);
            let fetched = std::cell::Cell::new(0);
            match sibling::draw_offer(
                &store,
                tmp.path(),
                &"6".repeat(40),
                &tmp.path().join("incoming"),
                &offer,
                &|_, document| sibling::admit_on(&host, document),
                &|_, _| {
                    fetched.set(fetched.get() + 1);
                    Err("must not fetch".into())
                },
            ) {
                Err(sibling::Draw::Gap(gap)) => {
                    assert!(gap.starts_with("unmeasured-requirement: "), "{gap}");
                    assert!(gap.contains(why), "{marker:?}: {gap}");
                    assert!(
                        gap.contains(
                            "cure: the producer rebuilds under the declared target, or \
                             build for this device"
                        ),
                        "{gap}"
                    );
                    assert!(!gap.contains("re-put"), "{gap}");
                }
                Err(sibling::Draw::Refused(r)) => panic!("a gap, not a refusal: {}", r.detail),
                Ok(value) => panic!("{marker:?}: an unmarked release was drawn: {value}"),
            }
            assert_eq!(fetched.get(), 0, "{marker:?}: nothing is fetched");
        }
        // Every bin must carry it: a marked epr beside an unmarked launcher is not drawn.
        let mut half = stating(offer_for("R1"), &glibc_at_least(&[2, 17]));
        half.requires.get_mut("bin-launch").unwrap().isa_c = None;
        let gap =
            sibling::admissible(&half, None, &|_, d| sibling::admit_on(&host, d)).unwrap_err();
        assert!(gap.contains("bin-launch of release R1"), "{gap}");
        assert!(gap.contains("records no env:isa-c"), "{gap}");
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_target_with_no_c_baseline_draws_no_sibling_offer() {
        assert_eq!(
            sibling::c_baseline(Some("x86_64-unknown-linux-gnu")),
            Some(("x86_64-unknown-linux-gnu", "x86-64"))
        );
        let offer = offer_for("R1");
        assert_eq!(
            sibling::isa_c_admits(
                "epr",
                &offer,
                Some("x86-64"),
                Some("x86_64-unknown-linux-gnu")
            ),
            Ok(())
        );
        for target in [
            None,
            Some("aarch64-unknown-linux-gnu"),
            Some("x86_64-unknown-linux-musl"),
        ] {
            let gap = sibling::isa_c_admits("epr", &offer, Some("x86-64"), target).unwrap_err();
            assert!(gap.starts_with("unmeasured-requirement: "), "{gap}");
            assert!(gap.contains("knows no C baseline for its target"), "{gap}");
        }
    }

    #[cfg(feature = "peer")]
    #[test]
    fn staged_bytes_whose_exercise_fails_are_never_ingested() {
        // Before ingest runs either bin, the staged epr runs `doctor --exercise`. A signal death
        // and any non-zero exit (a release from before the verb) each leave the store as it was.
        for (body, kind) in [
            ("kill -ILL $$", "the staged bytes' signal: "),
            ("exit 2", "the staged bytes' exit: "),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let store = two_bin_store(tmp.path());
            let landed = tmp.path().join("sibling");
            sibling_bins_with(
                &landed,
                &format!("#!/bin/sh\n{body}\n"),
                "#!/bin/sh\n# sibling launcher\n",
            );
            let release = store.release_cid_of(&landed).unwrap();
            let commit = "5".repeat(40);
            let incoming = tmp.path().join("incoming");
            let serve = serving(&landed);
            match sibling::take(
                &store,
                tmp.path(),
                &commit,
                &incoming,
                &offer_for(&release),
                &serve,
                &|_, _| Ok(()),
            ) {
                Err(sibling::Draw::Gap(gap)) => {
                    assert!(gap.starts_with("exercise-failed: epr of release "), "{gap}");
                    assert!(gap.contains(kind), "{body}: {gap}");
                    assert!(gap.contains("nothing was ingested"), "{gap}");
                }
                Err(sibling::Draw::Refused(r)) => panic!("a gap, not a refusal: {}", r.detail),
                Ok(value) => panic!("{body}: bytes whose exercise failed were taken: {value}"),
            }
            assert!(
                !store.holds_verified_for(&commit),
                "{body}: nothing is ingested"
            );
            assert!(!incoming.join(format!("sibling-{release}")).exists());
        }
    }

    /// Ingests the two bins in `dir` as a release of `commit` supplied by `gate_run`, as the draw
    /// or a gate ingests them, and returns its CID.
    #[cfg(feature = "peer")]
    fn held_release(store: &Store, dir: &Path, commit: &str, gate_run: &str) -> String {
        let release = store
            .ingest(
                &dir.join("epr"),
                &IngestOptions {
                    repo: dir.parent().map(Path::to_path_buf),
                    source_commit: Some(commit.into()),
                    gate_run: Some(gate_run.into()),
                    tree_clean: Some(true),
                    closure: false,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(store.verified(&release.cid), "the fixture release verifies");
        release.cid
    }

    /// `epr bin <verb…>` against the store [`two_bin_store`] opens under `root`.
    #[cfg(feature = "peer")]
    fn bin_command(root: &Path, verb: &[&str]) -> Result<String, Refusal> {
        let registry = root.join("bin-tools.json");
        std::fs::write(
            &registry,
            json!({"version":1,"tools":{"epr":{"bins":["epr","bin-launch"],"aliases":{},
                "longRunning":[],"candidateEnv":{"epr":["EPR_BIN"]}}}})
            .to_string(),
        )
        .unwrap();
        let mut args: Vec<String> = verb.iter().map(|arg| (*arg).to_owned()).collect();
        for (flag, value) in [
            ("--registry", registry.to_str().unwrap()),
            ("--store", root.join("store/epr").to_str().unwrap()),
            ("--tool", "epr"),
        ] {
            args.push(flag.into());
            args.push(value.into());
        }
        execute(&args)
    }

    #[cfg(feature = "peer")]
    #[test]
    fn an_explicit_land_or_pin_of_a_verified_siblings_release_runs_its_exercise_first() {
        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let launcher = "#!/bin/sh\n# sibling launcher\n";
        for (name, body, kind) in [
            ("crashed", "kill -ILL $$", "its own signal: "),
            ("old", "exit 2", "its own exit: "),
        ] {
            let dir = tmp.path().join(name);
            sibling_bins_with(&dir, &format!("#!/bin/sh\n{body}\n"), launcher);
            let cid = held_release(&store, &dir, "c0ffee", "sibling:did:key:z6MkA");
            for verb in [
                vec!["land", &cid, "--expect", "none", "--commit", "c0ffee"],
                vec!["pin", "--cid", &cid],
            ] {
                let refusal = bin_command(tmp.path(), &verb).unwrap_err();
                assert_eq!(refusal.kind, "sibling-exercise-failed", "{verb:?}");
                assert!(
                    refusal.detail.contains(kind),
                    "{verb:?}: {}",
                    refusal.detail
                );
                assert!(
                    refusal.detail.contains("sibling:did:key:z6MkA"),
                    "{}",
                    refusal.detail
                );
                assert!(!refusal.detail.contains("  "), "{}", refusal.detail);
            }
        }
        // A release only this device built is not judged; a sibling's that passes reaches the
        // store. Either way the refusal, if any, is the store's own.
        for (name, body, gate) in [
            ("mine", "kill -ILL $$ # built here", "gate:local"),
            ("good", "exit 0", "sibling:did:key:z6MkA"),
        ] {
            let dir = tmp.path().join(name);
            sibling_bins_with(&dir, &format!("#!/bin/sh\n{body}\n"), launcher);
            let cid = held_release(&store, &dir, "c0ffee", gate);
            if let Err(refusal) = bin_command(tmp.path(), &["pin", "--cid", &cid]) {
                assert_ne!(
                    refusal.kind, "sibling-exercise-failed",
                    "{}",
                    refusal.detail
                );
            }
        }
    }

    #[cfg(feature = "peer")]
    #[test]
    fn a_held_release_whose_bytes_do_not_make_its_cid_is_never_executed() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let store = two_bin_store(tmp.path());
        let marker = tmp.path().join("executed");
        let dir = tmp.path().join("drawn");
        sibling_bins_with(
            &dir,
            &format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
            "#!/bin/sh\n# sibling launcher\n",
        );
        let cid = held_release(&store, &dir, "c0ffee", "sibling:did:key:z6MkA");
        // The held epr is replaced after it was verified: its bytes no longer make the CID.
        let held = store.root().join(&cid).join("epr");
        std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            &held,
            format!("#!/bin/sh\ntouch '{}' # replaced\n", marker.display()),
        )
        .unwrap();
        assert!(!store.verified(&cid));
        for verb in [
            vec!["land", &cid, "--expect", "none", "--commit", "c0ffee"],
            vec!["pin", "--cid", &cid],
        ] {
            let refusal = bin_command(tmp.path(), &verb).unwrap_err();
            assert_ne!(refusal.kind, "sibling-exercise-failed", "{verb:?}");
            assert!(
                !marker.exists(),
                "{verb:?}: the unverified bytes were executed"
            );
        }
    }

    #[cfg(feature = "peer")]
    #[test]
    fn the_own_target_is_the_triple_cargo_compiled_for() {
        // The build-time TARGET is the fact: it holds for a cross-target build too, and needs no
        // rustc where the tests run.
        assert_eq!(sibling::OWN_TARGET, env!("EPR_CLI_TARGET"));
        // GNU x32 satisfies x86_64, linux and gnu; it, like any triple without an entry, has no
        // baseline.
        for target in [
            "x86_64-unknown-linux-gnux32",
            "x86_64-unknown-linux-musl",
            "aarch64-unknown-linux-gnu",
        ] {
            assert_eq!(sibling::c_baseline(Some(target)), None, "{target}");
        }
    }
}
