use super::{
    files,
    follow_record::{FollowOutcome, Noted},
    landing::{Expect, Transition},
    offer::FollowBuilt,
    source::{self, CommandSpec},
    FollowBuild, IngestOptions, Pin, Refusal, Release, Result, Status, Store,
};
use crate::session::{self, SessionIdentity};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    fs,
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

/// How one attempt may compile, and what it compiled.
struct BuildAttempt<'a> {
    role: &'a FollowBuild,
    env: &'a dyn Fn(&str) -> Option<String>,
    built: RefCell<Option<FollowBuilt>>,
}

impl<'a> BuildAttempt<'a> {
    fn new(role: &'a FollowBuild, env: &'a dyn Fn(&str) -> Option<String>) -> Self {
        Self {
            role,
            env,
            built: RefCell::new(None),
        }
    }
}

struct PrepareOptions<'a> {
    mode: ark_core::declaration::FollowMode,
    pin: Option<&'a str>,
    expect: Expect,
    /// A follow attempt's slot for the release it stages, filled before landing is tried.
    candidate: Option<&'a RefCell<Option<String>>>,
    build: &'a BuildAttempt<'a>,
}

struct AdoptOptions<'a> {
    expect: Expect,
    candidate: Option<&'a RefCell<Option<String>>>,
    build: &'a BuildAttempt<'a>,
}

/// The PATH the gate builds epr under and its producer describes the build with
/// (`genesis/orchestrator/native-build-path.sh`). None where a tool is missing there: the build then
/// keeps this process's PATH, and the producer offers nothing.
pub(super) fn fixed_build_path(env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    let cargo_home = env("CARGO_HOME")
        .filter(|home| !home.is_empty())
        .or_else(|| env("HOME").map(|home| format!("{home}/.cargo")))?;
    let dirs = [
        format!("{cargo_home}/bin"),
        "/usr/local/bin".to_owned(),
        "/usr/bin".to_owned(),
        "/bin".to_owned(),
    ];
    let runs = |file: &Path| {
        fs::metadata(file).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    ["cargo", "rustc", "cc", "ld"]
        .iter()
        .all(|tool| dirs.iter().any(|dir| runs(&Path::new(dir).join(tool))))
        .then(|| dirs.join(":"))
}

/// The bound on one brit build attempt. One that runs out is reported as such, with how to
/// continue: the attempts share `<target>/brit-follow/<commit12>`, which outlives the checkout.
const BRIT_BUILD_BOUND: Duration = Duration::from_secs(1800);

impl Store {
    pub(super) fn committed_current(&self) -> Option<String> {
        self.root
            .join("current.json")
            .is_file()
            .then(|| self.head("current"))
            .flatten()
    }
    /// Reconstruct the status view. Optional lazy pin creation follows normal resolution.
    pub fn status(
        &self,
        identity: &SessionIdentity,
        commit: Option<&str>,
        create_pin: bool,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Status> {
        if create_pin {
            self.repair_heads()?;
        }
        let head = self.head("current");
        if create_pin && head.is_some() && identity.session.is_some() {
            self.pin(identity, None, false, None)?;
        }
        let resolved = self
            .resolve_mode(None, Some(identity), env, false, create_pin)
            .ok();
        let pin = self.existing_pin(identity).map(|p| p.cid);
        let candidates = self
            .records()
            .into_iter()
            .filter(|r| commit.is_none_or(|c| r.source(c).is_some()))
            .collect();
        Ok(Status {
            tool: self.tool.clone(),
            store: self.root.clone(),
            session: identity.session.clone(),
            session_cid: pin.clone(),
            behind: pin.is_some() && head.is_some() && pin != head,
            verified_current: head.as_ref().is_some_and(|cid| self.verified(cid)),
            head,
            source: resolved
                .as_ref()
                .map_or("unresolved", |r| r.source.as_str())
                .into(),
            resolved_cid: resolved.as_ref().and_then(|r| r.cid.clone()),
            resolved: resolved.map(|r| r.path),
            candidates,
            head_repair_needed: self.head_repair_needed(),
        })
    }
    /// Keep current, previous, every live owner, and fourteen days of ingest/use history.
    pub fn gc(&self, proc_root: &Path, at: Option<u64>) -> Result<Value> {
        let at = at.unwrap_or_else(|| self.now_seconds());
        let _lock = files::Lock::acquire(&self.root, files::MUTATION_WAIT)?;
        self.require_migrated()?;
        let mut keep: BTreeSet<_> = [self.head("current"), self.head("previous")]
            .into_iter()
            .flatten()
            .collect();
        let records = self.records();
        let recent = |seconds| at.saturating_sub(seconds) < files::GRACE;
        for record in &records {
            let used = self
                .artifact(&record.cid)?
                .join(".used")
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            if files::parse_time(record.last_ingested_at()).is_some_and(recent)
                || used.is_some_and(|d| recent(d.as_secs()))
            {
                keep.insert(record.cid.clone());
            }
        }
        // A release a live process executes stays, however old: a long-running tool can be
        // several landings behind, and is the one a supervisor would start again.
        let store = self
            .root
            .canonicalize()
            .unwrap_or_else(|_| self.root.clone());
        for process in files::children(proc_root) {
            if let Some(cid) = fs::read_link(process.join("exe")).ok().and_then(|exe| {
                exe.strip_prefix(&store)
                    .ok()?
                    .iter()
                    .next()?
                    .to_str()
                    .map(str::to_owned)
            }) {
                keep.insert(cid);
            }
        }
        let mut removed_sessions = Vec::new();
        for path in files::children(&self.root.join("sessions")) {
            let pin: Option<Pin> = files::read_json(&path);
            let retain = pin.as_ref().is_some_and(|pin| {
                if files::require_cid(&pin.cid).is_err() {
                    return false;
                }
                match (pin.owner_pid, pin.owner_start_time.as_deref()) {
                    (Some(pid), Some(start)) => session::process_start_time(proc_root, pid)
                        .is_some_and(|now| now.to_string() == start),
                    _ => files::parse_time(&pin.pinned_at).is_some_and(recent),
                }
            });
            if retain {
                if let Some(pin) = pin {
                    keep.insert(pin.cid);
                }
            } else {
                fs::remove_file(&path)?;
                removed_sessions.push(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        // slice B: cross-device custody must add publisher/second-device obligations to keep here.
        let mut removed = Vec::new();
        for record in records {
            if !keep.contains(&record.cid) {
                fs::remove_dir_all(self.artifact(&record.cid)?)?;
                removed.push(record.cid);
            }
        }
        removed.sort();
        removed_sessions.sort();
        Ok(json!({"kept":keep,"removed":removed,"removedSessions":removed_sessions}))
    }
    /// Seed a store locally before attempting builds or downloads. A verified current needs no network.
    pub fn bootstrap(&self, repo: &Path, closure: Option<&Path>) -> Result<Release> {
        self.bootstrap_for_build(repo, closure, &FollowBuild::Builder)
    }

    /// Seed a store while honoring this device's declared local-build role.
    pub fn bootstrap_for_build(
        &self,
        repo: &Path,
        closure: Option<&Path>,
        build: &FollowBuild,
    ) -> Result<Release> {
        self.repair_heads()?;
        let expected = self.committed_current();
        if let Some(cid) = expected
            .clone()
            // Admissible, not merely verified: a same-commit epr-only current would otherwise
            // stand forever once the declaration adds bin-launch.
            .filter(|c| self.root.join("current.json").is_file() && self.admissible(c))
        {
            return self
                .record(&cid)
                .ok_or_else(|| Refusal::new("unverified-current", "missing current record"));
        }
        if self.config.source["kind"] == "repository" {
            let head = self.git(repo, &["rev-parse", "HEAD"])?;
            let mut eligible = Vec::new();
            for record in self
                .records()
                .into_iter()
                .filter(|r| self.admissible(&r.cid))
            {
                for source in std::iter::once(&record.provenance).chain(&record.sources) {
                    let commit = &source.source_commit;
                    if source.tree_clean
                        && self.require_published(repo, commit).is_ok()
                        && self.descends(repo, commit, &head)?
                    {
                        let distance = self
                            .git(repo, &["rev-list", "--count", &format!("{commit}..{head}")])
                            .ok()
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(u64::MAX);
                        eligible.push((distance, commit.clone(), record.cid.clone()));
                    }
                }
            }
            eligible.sort();
            eligible.dedup();
            for (_, commit, cid) in eligible {
                match self.land_mode(
                    &cid,
                    &commit,
                    repo,
                    Transition::Forward,
                    true,
                    Expect::Prior(expected.clone()),
                ) {
                    Ok(record) => return Ok(record),
                    Err(error) if error.kind == "current-moved" => return Err(error),
                    Err(_) => {}
                }
            }
        }
        let state = self.source_state(repo)?;
        if state["clean"] != true {
            return Err(Refusal::new(
                "bootstrap-dirty",
                "bootstrap requires clean source inputs",
            ));
        }
        let commit = state["head"]
            .as_str()
            .ok_or_else(|| Refusal::new("source-mismatch", "missing HEAD"))?;
        self.adopt(
            repo,
            commit,
            closure,
            "bootstrap",
            AdoptOptions {
                expect: Expect::Prior(expected),
                candidate: None,
                build: &BuildAttempt::new(build, &files::env),
            },
        )
    }
    fn adopt(
        &self,
        repo: &Path,
        commit: &str,
        closure: Option<&Path>,
        gate: &str,
        options: AdoptOptions<'_>,
    ) -> Result<Release> {
        self.prepare_declared(
            repo,
            commit,
            closure,
            gate,
            PrepareOptions {
                mode: ark_core::declaration::FollowMode::Apply,
                pin: None,
                expect: options.expect,
                candidate: options.candidate,
                build: options.build,
            },
        )
    }
    /// Prefer an explicit pin, then the most recently ingested matching release. Reingests count
    /// through source-row timestamps, adoption events do not count, and equal times tie by CID.
    fn prepare_declared(
        &self,
        repo: &Path,
        commit: &str,
        closure: Option<&Path>,
        gate: &str,
        options: PrepareOptions<'_>,
    ) -> Result<Release> {
        let pin = options.pin;
        let mut records = self.records();
        if let Some(pin) = pin {
            records.sort_by_key(|record| record.cid != pin);
        }
        for record in records {
            // Historical closures remain valid custody for existing sessions, but
            // following a changed declaration must supply every declared executable.
            let complete = self
                .config
                .bins
                .iter()
                .all(|bin| record.bins.contains_key(bin));
            if record.source(commit).is_some_and(|s| s.tree_clean)
                && (complete || pin == Some(record.cid.as_str()))
                && self.verified(&record.cid)
            {
                return self.finish_declared(record, commit, repo, &options);
            }
        }
        let mut attempts = vec![
            format!(
                "verified current unavailable (epr bin status --tool {} --json)",
                self.tool
            ),
            format!(
                "no verified stored candidate for wanted commit (epr bin status --tool {} \
                 --commit {commit} --json)",
                self.tool
            ),
        ];
        if let Some(closure) = closure {
            match self.ingest(
                closure,
                &IngestOptions {
                    repo: Some(repo.into()),
                    source_commit: Some(commit.into()),
                    gate_run: Some(gate.into()),
                    tree_clean: Some(true),
                    closure: true,
                    ..Default::default()
                },
            ) {
                Ok(record) => return self.finish_declared(record, commit, repo, &options),
                Err(e) => attempts.push(format!(
                    "local closure: {}; epr bin ingest --tool {} --closure {}",
                    e.kind,
                    self.tool,
                    closure.display()
                )),
            }
        } else {
            attempts.push(
                "no local closure supplied (epr bin ingest --tool <tool> --closure <path>)".into(),
            );
        }
        // Finding 4: every path below ends at a landing or a check that requires publication,
        // so an unpublished commit refuses now rather than after a compile of up to 30 min.
        let published_commit = if self.config.source["kind"] == "gitlink" {
            self.git(repo, &["rev-parse", "HEAD"])?
        } else {
            commit.to_owned()
        };
        if let Err(detail) = self.published_on(repo, &published_commit) {
            attempts.push("nothing built: the commit would refuse at landing".into());
            return Err(Refusal::new(
                "unpublished",
                format!("{detail}; {}", attempts.join("; ")),
            ));
        }
        if let FollowBuild::NotBuilder { role, draw_from } = options.build.role {
            let sibling = if draw_from.starts_with("no sibling path for ") {
                draw_from.to_string()
            } else {
                format!("draw it from {draw_from} once it holds one")
            };
            return Err(Refusal::new(
                "not-a-builder",
                format!(
                    "no release for {commit}; this device does not build (build-role {role}); \
                     attempts: {}; {sibling}; declare this device a builder: epr device \
                     build-role builder --until <RFC3339>; retry: epr bin follow --tool {} \
                     --repo {}",
                    attempts.join("; "),
                    self.tool,
                    repo.display(),
                ),
            ));
        }
        // A host with no build target says so, rather than folding it into the build attempts.
        let target = match self.build_target_with(repo, options.build.env) {
            Ok(target) => target,
            Err(e) => {
                return Err(Refusal::new(
                    "cannot-build",
                    format!(
                        "this host cannot build {} ({}: {}); {}",
                        self.tool,
                        e.kind,
                        e.detail,
                        attempts.join("; ")
                    ),
                ));
            }
        };
        match self.build_release_in(
            &target,
            repo,
            commit,
            gate,
            &mut attempts,
            options.build.env,
        ) {
            Ok(record) => {
                // brit's build may be a download, so only epr's is known to be compiled here.
                if self.tool == "epr" {
                    *options.build.built.borrow_mut() = Some(FollowBuilt {
                        cid: record.cid.clone(),
                        target,
                    });
                }
                self.finish_declared(record, commit, repo, &options)
            }
            Err(e) => {
                attempts.push(format!("{}: {}", e.kind, e.detail));
                Err(Refusal::new("bootstrap-unavailable", attempts.join("; ")))
            }
        }
    }
    fn finish_declared(
        &self,
        mut record: Release,
        commit: &str,
        repo: &Path,
        options: &PrepareOptions<'_>,
    ) -> Result<Release> {
        if let Some(slot) = options.candidate {
            *slot.borrow_mut() = Some(record.cid.clone());
        }
        if options.pin.is_some_and(|pin| pin != record.cid) {
            return Err(Refusal::new(
                "release-pin-mismatch",
                "candidate differs from the device manifest pin",
            ));
        }
        if options.mode.applies() {
            return self.land_mode(
                &record.cid,
                commit,
                repo,
                Transition::Forward,
                false,
                options.expect.clone(),
            );
        }
        self.require_published(repo, commit)?;
        self.require_attestation(&mut record, commit, repo, false)?;
        self.save(&record)?;
        Ok(record)
    }
    /// Stage and verify an observed head without moving current; canary/apply retain the
    /// existing attestation and health floor before landing. A pin constrains the release.
    ///
    /// Every attempt leaves its outcome in the store's `follow.json` (see `last_follow`).
    pub fn follow_declared(
        &self,
        repo: &Path,
        closure: Option<&Path>,
        follow: &ark_core::declaration::Follow,
    ) -> Result<Value> {
        self.follow_declared_for_build(repo, closure, follow, &FollowBuild::Builder)
    }

    /// Follow the declaration with the device's explicit local-build role. Stored, supplied and
    /// sibling-drawn releases retain their existing admission path; only the compile fallback is
    /// role-gated.
    pub fn follow_declared_for_build(
        &self,
        repo: &Path,
        closure: Option<&Path>,
        follow: &ark_core::declaration::Follow,
        build: &FollowBuild,
    ) -> Result<Value> {
        self.follow_noting_build(repo, closure, follow, build)
            .map(|(value, _)| value)
    }

    /// [`Self::follow_declared_for_build`], with the epr release this attempt compiled, if it
    /// compiled one. [`Self::offer_followed`] takes both.
    pub fn follow_noting_build(
        &self,
        repo: &Path,
        closure: Option<&Path>,
        follow: &ark_core::declaration::Follow,
        build: &FollowBuild,
    ) -> Result<(Value, Option<FollowBuilt>)> {
        self.follow_declared_with(repo, closure, follow, build, &files::env)
    }

    /// [`Self::follow_noting_build`], reading the build's environment through `env`.
    pub(super) fn follow_declared_with(
        &self,
        repo: &Path,
        closure: Option<&Path>,
        follow: &ark_core::declaration::Follow,
        build: &FollowBuild,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<(Value, Option<FollowBuilt>)> {
        let attempt = BuildAttempt::new(build, env);
        let value = self.recorded_follow(repo, follow.mode.label(), |noted| {
            if follow.mode.applies() && follow.pin.is_none() {
                return self.follow_unrecorded(repo, closure, noted, &attempt);
            }
            let expected = self.committed_current();
            let state = self.source_state(repo)?;
            let commit = state["head"]
                .as_str()
                .ok_or_else(|| Refusal::new("source-mismatch", "no source HEAD"))?;
            noted.commit = Some(commit.to_owned());
            if state["clean"] != true {
                return Err(Refusal::new("checkout-dirty", repo.display().to_string()));
            }
            let record = self.prepare_declared(
                repo,
                commit,
                closure,
                "follow",
                PrepareOptions {
                    mode: follow.mode,
                    pin: follow.pin.as_deref(),
                    expect: Expect::Prior(expected),
                    candidate: Some(&noted.candidate),
                    build: &attempt,
                },
            )?;
            Ok(json!({"followed":follow.mode.applies(), "observed":record.cid, "mode":follow.mode}))
        })?;
        Ok((value, attempt.built.into_inner()))
    }
    #[cfg(test)]
    pub(super) fn build_release(
        &self,
        repo: &Path,
        commit: &str,
        gate: &str,
        attempts: &mut Vec<String>,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Release> {
        let target = self.build_target_with(repo, env)?;
        self.build_release_in(&target, repo, commit, gate, attempts, env)
    }
    /// Build `commit` in the cargo target directory `target`, and register the release.
    fn build_release_in(
        &self,
        target: &Path,
        repo: &Path,
        commit: &str,
        gate: &str,
        attempts: &mut Vec<String>,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Release> {
        if self.tool == "epr" {
            for offline in [true, false] {
                // The gate's own package arguments (eprfs-ingest.sh): `offer_followed` hands this
                // slot to the gate's producer, which replays the build with them.
                let mut spec = CommandSpec::new(
                    "cargo",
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
                    ],
                );
                if offline {
                    spec.args.push("--offline".into());
                }
                spec.cwd = Some(repo.join("elohim/eprfs"));
                spec.timeout = Duration::from_secs(1800);
                spec.env = self.build_environment(repo, target);
                if let Some(path) = fixed_build_path(env) {
                    spec.env.insert("PATH".into(), Some(path));
                }
                if !offline && env("CARGO_NET_OFFLINE").as_deref() == Some("true") {
                    attempts.push("network build disabled by CARGO_NET_OFFLINE=true (CARGO_NET_OFFLINE=false cargo build --locked --bin epr --features elohim-epr-cli/blob-store)".into());
                    continue;
                }
                if self.run(&spec).is_ok_and(|o| o.success) {
                    if self.peer_first {
                        let binary = target.join("debug/epr");
                        let exercise =
                            CommandSpec::new(binary.to_string_lossy(), ["doctor", "--exercise"]);
                        if !self.run(&exercise)?.success {
                            return Err(Refusal::new(
                                "exercise-failed",
                                "locally built EPR failed doctor --exercise",
                            ));
                        }
                    }
                    return self.ingest(
                        &target.join("debug/epr"),
                        &IngestOptions {
                            source_commit: Some(commit.into()),
                            tree_clean: Some(true),
                            gate_run: Some(
                                if self.peer_first {
                                    "local-locked-build"
                                } else {
                                    gate
                                }
                                .into(),
                            ),
                            payload_formats: Some("blob-store-v1,directory-v1".into()),
                            ..Default::default()
                        },
                    );
                }
                attempts.push(format!(
                    "cargo build {}--locked --bin epr --features elohim-epr-cli/blob-store failed",
                    if offline { "--offline " } else { "" }
                ));
            }
            return Err(Refusal::new(
                "build-failed",
                "all local and network builds failed",
            ));
        }
        if self.config.source["kind"] == "repository" {
            return self.build_declared(repo, commit, gate, attempts, env, target);
        }
        // Build an exact gitlink checkout, never modify the user's brit submodule checkout.
        fs::create_dir_all(&self.root)?;
        let work = files::temporary(&self.root.join("build"));
        let git_dir = self.brit_git_dir(repo)?;
        let added = self.git_ok(
            &git_dir,
            &[
                "worktree",
                "add",
                "--detach",
                &work.to_string_lossy(),
                commit,
            ],
        );
        if added {
            let built = (|| {
                let build_target = target
                    .join("brit-follow")
                    .join(commit.get(..12).unwrap_or(commit));
                for stage in 0..3 {
                    if stage > 0 && env("CARGO_NET_OFFLINE").as_deref() == Some("true") {
                        attempts.push("network build disabled (CARGO_NET_OFFLINE=false cargo build --locked --profile release-github)".into());
                        break;
                    }
                    let mut spec = CommandSpec::new(
                        "cargo",
                        [
                            "build",
                            "--locked",
                            "--profile",
                            "release-github",
                            "-p",
                            "brit-cli",
                            "--bin",
                            "brit",
                            "--bin",
                            "brit-rebase-retained",
                            "-p",
                            "brit-build-ref",
                            "--bin",
                            "brit-build-ref",
                            "-p",
                            "brit-verify",
                            "--bin",
                            "brit-verify",
                            "--no-default-features",
                            "--features",
                            "brit-cli/max-pure",
                        ],
                    );
                    spec.cwd = Some(work.clone());
                    spec.timeout = BRIT_BUILD_BOUND;
                    spec.env = self.build_environment(repo, &build_target);
                    spec.env.insert("CARGO_BUILD_JOBS".into(), Some("1".into()));
                    for key in ["CARGO_REGISTRIES_ELOHIM_TOKEN", "NPM_TOKEN"] {
                        spec.env.insert(key.into(), None);
                    }
                    if stage == 0 {
                        spec.args.push("--offline".into());
                    }
                    if stage == 2 {
                        let credentials = source::registry_credential(env);
                        if credentials.is_empty() {
                            attempts.push("authenticated build unavailable (set CARGO_REGISTRIES_ELOHIM_TOKEN or NPM_TOKEN, then epr bin bootstrap --tool brit)".into());
                            break;
                        }
                        spec.env.extend(credentials);
                    }
                    // A bound that expires is the runner's `command-timeout`, not a failed exit.
                    let ran = self.run(&spec);
                    if ran.as_ref().is_ok_and(|o| o.success) {
                        let release = build_target.join("release-github");
                        let mut sums = std::collections::BTreeMap::new();
                        for bin in &self.config.bins {
                            sums.insert(bin.clone(), files::file_cid(&release.join(bin))?);
                        }
                        for (alias, bin) in &self.config.aliases {
                            sums.insert(alias.clone(), sums[bin].clone());
                        }
                        files::atomic_bytes(
                            &release.join("sums.cbor"),
                            &super::sums_manifest(&sums)?,
                            0o444,
                        )?;
                        return self.ingest(
                            &release,
                            &IngestOptions {
                                source_commit: Some(commit.into()),
                                tree_clean: Some(true),
                                gate_run: Some(gate.into()),
                                ..Default::default()
                            },
                        );
                    }
                    let command = format!(
                        "cargo build {}--locked --profile release-github",
                        if stage == 0 { "--offline " } else { "" }
                    );
                    let stage = ["offline", "anonymous", "authenticated"][stage];
                    attempts.push(match ran {
                        Err(e) if e.kind == "command-timeout" => format!(
                            "brit build {stage} ran out of its {} s bound ({command}); every \
                             attempt builds into {} and only the checkout is removed, so running \
                             the command that started this build again with the same repository \
                             and store options (`epr bin follow --tool brit` on a device that \
                             follows bin:brit, otherwise `epr bin bootstrap --tool brit`) reuses \
                             the artifacts already compiled there",
                            BRIT_BUILD_BOUND.as_secs(),
                            build_target.display()
                        ),
                        _ => format!("brit build {stage} failed ({command})"),
                    });
                }
                Err(Refusal::new(
                    "brit-build-failed",
                    "build attempts exhausted",
                ))
            })();
            let _ = self.git_output(
                &git_dir,
                &["worktree", "remove", "--force", &work.to_string_lossy()],
            );
            if built.is_ok() {
                return built;
            }
        } else {
            attempts.push("exact source unavailable (git fetch origin <pin>; git worktree add --detach <dir> <pin>)".into());
        }
        if env("CARGO_NET_OFFLINE").as_deref() == Some("true") {
            return Err(Refusal::new(
                "brit-bytes-unavailable",
                "release download disabled by offline mode",
            ));
        }
        let download = files::temporary(&self.root.join("download"));
        fs::create_dir_all(&download)?;
        let result = (|| {
            let release = format!(
                "{}{}",
                self.config.source["releasePrefix"]
                    .as_str()
                    .unwrap_or("brit-build-"),
                commit.get(..12).unwrap_or(commit)
            );
            let mut spec = CommandSpec::new(
                "gh",
                [
                    "release",
                    "download",
                    &release,
                    "--repo",
                    self.config.source["repo"]
                        .as_str()
                        .unwrap_or("ethosengine/brit"),
                    "--dir",
                    &download.to_string_lossy(),
                ],
            );
            spec.timeout = Duration::from_secs(120);
            if !self.run(&spec).is_ok_and(|o| o.success) {
                return Err(Refusal::new(
                    "brit-bytes-unavailable",
                    format!("gh release download {release} --repo ethosengine/brit failed"),
                ));
            }
            use std::os::unix::fs::PermissionsExt;
            for bin in &self.config.bins {
                if self.tool == "brit"
                    && bin == "brit-rebase-retained"
                    && !download.join(bin).try_exists()?
                {
                    continue;
                }
                fs::set_permissions(download.join(bin), fs::Permissions::from_mode(0o555))?;
            }
            self.ingest(
                &download,
                &IngestOptions {
                    source_commit: Some(commit.into()),
                    tree_clean: Some(true),
                    gate_run: Some(gate.into()),
                    ..Default::default()
                },
            )
        })();
        let _ = fs::remove_dir_all(download);
        result
    }
    /// Build a repository tool other than epr from its declaration: the package of
    /// `source.manifest`, told its own commit through `<TOOL>_SOURCE_COMMIT` so that its
    /// `--version` can answer for it.
    fn build_declared(
        &self,
        repo: &Path,
        commit: &str,
        gate: &str,
        attempts: &mut Vec<String>,
        env: &dyn Fn(&str) -> Option<String>,
        target: &Path,
    ) -> Result<Release> {
        for offline in [true, false] {
            let mut spec = CommandSpec::new("cargo", ["build", "--locked"]);
            for bin in &self.config.bins {
                spec.args.extend(["--bin".into(), bin.clone()]);
            }
            if offline {
                spec.args.push("--offline".into());
            } else if env("CARGO_NET_OFFLINE").as_deref() == Some("true") {
                attempts.push("network build disabled by CARGO_NET_OFFLINE=true".into());
                continue;
            }
            spec.cwd = Some(repo.join(self.cargo_dir()));
            spec.timeout = Duration::from_secs(1800);
            spec.env = self.build_environment(repo, target);
            spec.env.insert(
                format!("{}_SOURCE_COMMIT", self.tool.to_uppercase()),
                Some(commit.into()),
            );
            if self.run(&spec).is_ok_and(|o| o.success) {
                // The build read the tree for minutes: only one that is still this clean commit
                // vouches for the bytes.
                let state = self.source_state(repo)?;
                if state["clean"] != true || state["head"] != commit {
                    return Err(Refusal::new(
                        "source-changed",
                        format!(
                            "{}'s sources changed while it was built from {commit}; nothing \
                             registered",
                            self.tool
                        ),
                    ));
                }
                return self.ingest(
                    &target.join("debug").join(&self.config.bins[0]),
                    &IngestOptions {
                        source_commit: Some(commit.into()),
                        tree_clean: Some(true),
                        gate_run: Some(gate.into()),
                        ..Default::default()
                    },
                );
            }
            attempts.push(format!("cargo {} failed", spec.args.join(" ")));
        }
        Err(Refusal::new(
            "build-failed",
            "all local and network builds failed",
        ))
    }
    /// Follow an already published clean descendant held by this checkout. Every attempt
    /// leaves its outcome in the store's `follow.json` (see `last_follow`).
    pub fn follow(&self, repo: &Path, closure: Option<&Path>) -> Result<Value> {
        self.recorded_follow(repo, "apply", |noted| {
            let attempt = BuildAttempt::new(&FollowBuild::Builder, &files::env);
            self.follow_unrecorded(repo, closure, noted, &attempt)
        })
    }
    fn same_source_paths(&self, repo: &Path, old: &str, commit: &str) -> bool {
        let paths = self.source_paths(repo);
        let mut args = vec!["diff", "--quiet", old, commit, "--"];
        args.extend(paths.iter().map(String::as_str));
        self.git_ok(repo, &args)
    }

    /// Whether the installed complete release covers this published descendant's source. The
    /// installed commit and the release CID come from one read of `current.json`, so a concurrent
    /// activation cannot pair one release's ancestry with another's admissibility; activation
    /// still rechecks on its own.
    pub fn installed_covers(&self, repo: &Path, commit: &str) -> Result<bool> {
        let current = self.root.join("current.json");
        let landed: Value = if current.is_file() {
            files::read_json(&current).unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        let (Some(old), Some(cid)) = (
            landed["commit"].as_str(),
            landed["cid"]
                .as_str()
                .filter(|cid| files::require_cid(cid).is_ok()),
        ) else {
            return Ok(false);
        };
        Ok(self.admissible(cid)
            && self.descends(repo, old, commit)?
            && self.same_source_paths(repo, old, commit))
    }

    fn follow_unrecorded(
        &self,
        repo: &Path,
        closure: Option<&Path>,
        noted: &mut Noted,
        build: &BuildAttempt<'_>,
    ) -> Result<Value> {
        use FollowOutcome::{Refused, Unchanged};
        // The head is read once: the decision below, the prior a landing expects and the head an
        // unchanged answer names are all this one read of `current.json`.
        let landed: Value =
            files::read_json(&self.root.join("current.json")).unwrap_or(Value::Null);
        let expected = landed["cid"]
            .as_str()
            .filter(|cid| files::require_cid(cid).is_ok())
            .map(str::to_owned);
        noted.decided.clone_from(&expected);
        let Some(old) = landed["commit"].as_str().filter(|_| expected.is_some()) else {
            return Ok(noted.settle(
                Refused,
                "no-landed-head",
                "no landed head; bootstrap seeds the first one",
            ));
        };
        let state = self.source_state(repo)?;
        let commit = state["head"]
            .as_str()
            .ok_or_else(|| Refusal::new("source-mismatch", "no source HEAD"))?;
        noted.commit = Some(commit.to_owned());
        let inventory_complete = expected
            .as_deref()
            .and_then(|cid| self.record(cid))
            .is_some_and(|record| {
                self.config
                    .bins
                    .iter()
                    .all(|bin| record.bins.contains_key(bin))
            });
        if commit == old && inventory_complete {
            return Ok(noted.settle(
                Unchanged,
                "head-is-checkout",
                "the landed head is this checkout's HEAD",
            ));
        }
        let head = self.git(repo, &["rev-parse", "HEAD"])?;
        if let Err(unpublished) = self.require_published(repo, &head) {
            let why = format!("HEAD is not published on dev: {}", unpublished.detail);
            if self.tool == "brit" {
                return Err(Refusal::new("unpublished", why));
            }
            return Ok(noted.settle(Refused, "unpublished", &why));
        }
        if !self.descends(repo, old, commit)? {
            if self.tool == "brit" {
                return Err(Refusal::new(
                    "non-descendant",
                    "brit pin does not descend from landed head",
                ));
            }
            return Ok(noted.settle(
                Refused,
                "non-descendant",
                "HEAD does not descend from the landed head",
            ));
        }
        if self.tool == "epr" && inventory_complete && self.same_source_paths(repo, old, commit) {
            return Ok(noted.settle(
                Unchanged,
                "no-source-change",
                "no epr source change since the landed head",
            ));
        }
        if state["clean"] != true {
            return Ok(noted.settle(
                Refused,
                "checkout-dirty",
                &format!("{} sources are dirty in this checkout", self.tool),
            ));
        }
        let record = self.adopt(
            repo,
            commit,
            closure,
            "follow",
            AdoptOptions {
                expect: Expect::Prior(expected),
                candidate: Some(&noted.candidate),
                build,
            },
        )?;
        let mut value = serde_json::to_value(record)?;
        value["followed"] = json!(true);
        Ok(value)
    }
}
