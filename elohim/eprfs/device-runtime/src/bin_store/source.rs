use super::{files, Refusal, Result, Store};
use eprfs_core::BlobCid;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// One bounded external operation; credentials belong only in env.
#[derive(Clone)]
pub struct CommandSpec {
    /// Program name or absolute path.
    pub program: String,
    /// Arguments, excluding argv[0].
    pub args: Vec<String>,
    /// Optional working directory.
    pub cwd: Option<PathBuf>,
    /// Environment overrides; None removes a variable.
    pub env: BTreeMap<String, Option<String>>,
    /// Maximum elapsed runtime before the process group is killed.
    pub timeout: Duration,
}
impl CommandSpec {
    pub(super) fn new(
        program: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
            cwd: None,
            env: BTreeMap::new(),
            timeout: Duration::from_secs(60),
        }
    }
}
/// Output at the subprocess boundary.
#[derive(Debug, Clone)]
pub struct CommandOutput {
    /// True only for exit zero.
    pub success: bool,
    /// Standard output.
    pub stdout: String,
    /// Standard error, captured rather than printed (may contain external credentials).
    pub stderr: String,
}
/// A command refusal that retains a spawn error's raw operating-system code.
#[derive(Debug)]
pub struct CommandError {
    refusal: Refusal,
    raw_os_error: Option<i32>,
}
impl CommandError {
    /// Preserve a failed spawn for a caller that can recover from one specific OS error.
    pub fn spawn(program: &str, error: std::io::Error) -> Self {
        Self {
            refusal: Refusal::new("command-unavailable", format!("{program}: {error}")),
            raw_os_error: error.raw_os_error(),
        }
    }

    /// The spawn error's raw operating-system code, when this refusal came from spawning.
    pub fn raw_os_error(&self) -> Option<i32> {
        self.raw_os_error
    }

    /// Flatten the command error into the stable device-boundary refusal.
    pub fn into_refusal(self) -> Refusal {
        self.refusal
    }
}
impl From<Refusal> for CommandError {
    fn from(refusal: Refusal) -> Self {
        Self {
            refusal,
            raw_os_error: None,
        }
    }
}
impl From<std::io::Error> for CommandError {
    fn from(error: std::io::Error) -> Self {
        Refusal::from(error).into()
    }
}
/// External operations needed for source checks, health, builds and attestations.
pub trait Runner: Send + Sync {
    /// Execute one bounded command. Implementations must not print environment credentials.
    fn run(&self, command: &CommandSpec) -> Result<CommandOutput>;

    /// Execute while preserving a spawn error for a caller with a narrow recovery policy.
    fn run_with_spawn_error(
        &self,
        command: &CommandSpec,
    ) -> std::result::Result<CommandOutput, CommandError> {
        self.run(command).map_err(CommandError::from)
    }
}
/// Native subprocess implementation with a process-group timeout.
pub struct SystemRunner;
impl Runner for SystemRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput> {
        self.run_with_spawn_error(spec)
            .map_err(CommandError::into_refusal)
    }

    fn run_with_spawn_error(
        &self,
        spec: &CommandSpec,
    ) -> std::result::Result<CommandOutput, CommandError> {
        use std::os::unix::process::CommandExt;
        let mut command = Command::new(&spec.program);
        command
            .args(&spec.args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        if let Some(cwd) = &spec.cwd {
            command.current_dir(cwd);
        }
        for (k, v) in &spec.env {
            if let Some(v) = v {
                command.env(k, v);
            } else {
                command.env_remove(k);
            }
        }
        let mut child = command
            .spawn()
            .map_err(|error| CommandError::spawn(&spec.program, error))?;
        // Drain both pipes concurrently: a compiler can fill either pipe before exiting.
        let out = child.stdout.take();
        let err = child.stderr.take();
        let read = |pipe: Option<Box<dyn std::io::Read + Send>>| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                if let Some(mut pipe) = pipe {
                    let _ = pipe.read_to_end(&mut bytes);
                }
                bytes
            })
        };
        let out = read(out.map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
        let err = read(err.map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
        let start = Instant::now();
        let mut status = None;
        loop {
            if status.is_none() {
                status = child.try_wait()?;
            }
            if status.is_some() && out.is_finished() && err.is_finished() {
                break;
            }
            if start.elapsed() >= spec.timeout {
                // SAFETY: the child was placed in its own group at spawn; the negative pid targets only that group.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.wait();
                return Err(Refusal::new(
                    "command-timeout",
                    format!(
                        "{} exceeded {}ms including pipe drain",
                        spec.program,
                        spec.timeout.as_millis()
                    ),
                )
                .into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let stdout = String::from_utf8_lossy(&out.join().unwrap_or_default()).into_owned();
        let stderr = String::from_utf8_lossy(&err.join().unwrap_or_default()).into_owned();
        let status = status.ok_or_else(|| {
            Refusal::new(
                "command-timeout",
                format!("{} exceeded {}s", spec.program, spec.timeout.as_secs()),
            )
        })?;
        Ok(CommandOutput {
            success: status.success(),
            stdout,
            stderr,
        })
    }
}
impl Store {
    pub(super) fn run(&self, spec: &CommandSpec) -> Result<CommandOutput> {
        self.runner.run(spec)
    }
    pub(super) fn run_with_spawn_error(
        &self,
        spec: &CommandSpec,
    ) -> std::result::Result<CommandOutput, CommandError> {
        self.runner.run_with_spawn_error(spec)
    }
    pub(super) fn git(&self, repo: &Path, args: &[&str]) -> Result<String> {
        let out = self.git_output(repo, args)?;
        if !out.success {
            return Err(Refusal::new(
                "git-unavailable",
                format!("git {} failed", args.first().unwrap_or(&"")),
            ));
        }
        Ok(out.stdout.trim().into())
    }
    pub(super) fn git_output(&self, repo: &Path, args: &[&str]) -> Result<CommandOutput> {
        let mut spec = CommandSpec::new("git", args.iter().copied());
        spec.cwd = Some(repo.into());
        // A hook's git plumbing must not redirect source checks into the superproject.
        for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            spec.env.insert(key.into(), None);
        }
        spec.timeout = Duration::from_secs(15);
        self.run(&spec)
    }
    pub(super) fn git_ok(&self, repo: &Path, args: &[&str]) -> bool {
        self.git_output(repo, args).is_ok_and(|r| r.success)
    }
    /// Resolve the current repository root, honoring EPR_REPO_ROOT.
    pub fn repo_root(&self, repo: Option<&Path>) -> Result<PathBuf> {
        let start = files::env("EPR_REPO_ROOT")
            .map(PathBuf::from)
            .or_else(|| repo.map(Path::to_owned))
            .unwrap_or(std::env::current_dir()?);
        Ok(PathBuf::from(
            self.git(&start, &["rev-parse", "--show-toplevel"])?,
        ))
    }
    /// Source closure from Cargo metadata, falling back conservatively to the entire checkout.
    pub fn source_paths(&self, repo: &Path) -> Vec<String> {
        // Resolve for the host that builds epr only: unfiltered, an offline resolve needs every
        // platform's crates (android_system_properties, …) that no host build downloads, so cargo
        // exits 101 and every candidate reads as a dirty build of the whole tree.
        let Some(host) = self.host_triple() else {
            return vec![".".into()];
        };
        let manifest = repo.join("elohim/eprfs/Cargo.toml");
        let mut spec = CommandSpec::new(
            "cargo",
            [
                "metadata",
                "--format-version",
                "1",
                "--offline",
                "--filter-platform",
                &host,
                "--manifest-path",
                &manifest.to_string_lossy(),
            ],
        );
        spec.env.insert("RUSTFLAGS".into(), Some(String::new()));
        let result = self
            .run(&spec)
            .ok()
            .filter(|o| o.success)
            .and_then(|o| serde_json::from_str::<Value>(&o.stdout).ok());
        let Some(packages) = result
            .as_ref()
            .and_then(|v| v["packages"].as_array())
            .filter(|v| !v.is_empty())
        else {
            return vec![".".into()];
        };
        // This committed base is embedded by include_str! outside Cargo's package roots.
        let mut paths = std::collections::BTreeSet::from([
            "elohim/eprfs".into(),
            "genesis/orchestrator/manifests/runtime/workspace-device.manifest.json".into(),
        ]);
        let root = repo.canonicalize().unwrap_or(repo.into());
        for package in packages.iter().filter(|v| v["source"].is_null()) {
            let Some(manifest) = package["manifest_path"].as_str() else {
                return vec![".".into()];
            };
            let Some(dir) = Path::new(manifest).parent() else {
                return vec![".".into()];
            };
            let canonical = dir.canonicalize().unwrap_or(dir.into());
            let Ok(relative) = canonical.strip_prefix(&root) else {
                return vec![".".into()];
            };
            paths.insert(relative.to_string_lossy().into_owned());
        }
        paths.into_iter().collect()
    }
    /// The host target triple `rustc -vV` reports, or None when rustc cannot answer.
    fn host_triple(&self) -> Option<String> {
        let output = self
            .run(&CommandSpec::new("rustc", ["-vV"]))
            .ok()
            .filter(|o| o.success)?;
        output
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix("host:"))
            .map(|host| host.trim().to_owned())
            .filter(|host| !host.is_empty())
    }
    /// Committed source identity and cleanliness; hook ledgers outside the build closure do not count.
    pub fn source_state(&self, repo: &Path) -> Result<Value> {
        if self.config.source["kind"] == "gitlink" {
            let path = self.config.source["path"]
                .as_str()
                .ok_or_else(|| Refusal::new("gitlink-invalid", "missing source.path"))?;
            let line = self.git(repo, &["ls-tree", "HEAD", "--", path])?;
            let sha = line
                .strip_prefix("160000 commit ")
                .and_then(|s| s.split('\t').next())
                .filter(|s| s.len() == 40)
                .ok_or_else(|| Refusal::new("gitlink-invalid", path))?;
            let dirty = self.git(
                repo,
                &[
                    "status",
                    "--porcelain",
                    "--untracked-files=normal",
                    "--",
                    path,
                ],
            )?;
            let lines = format!("{path}\t{sha}\n");
            return Ok(json!({"head":sha,"clean":dirty.is_empty(),"status":dirty,
                "closure":[{"path":path,"tree":sha}],
                "closureCid":BlobCid::compute_bytes(lines.as_bytes()).to_string()}));
        }
        let head = self.git(repo, &["rev-parse", "HEAD"])?;
        let paths = self.source_paths(repo);
        let mut args = vec!["status", "--porcelain", "--untracked-files=normal", "--"];
        args.extend(paths.iter().map(String::as_str));
        let dirty = self.git(repo, &args)?;
        let mut closure = Vec::new();
        let mut lines = String::new();
        for path in paths {
            let object = if path == "." {
                "HEAD^{tree}".into()
            } else {
                format!("HEAD:{path}")
            };
            let tree = self.git(repo, &["rev-parse", "--verify", &object])?;
            lines.push_str(&format!("{path}\t{tree}\n"));
            closure.push(json!({"path":path,"tree":tree}));
        }
        Ok(json!({"head":head,"clean":dirty.is_empty(),"status":dirty,
            "closure":closure,"closureCid":BlobCid::compute_bytes(lines.as_bytes()).to_string()}))
    }
    pub(super) fn require_published(&self, repo: &Path, commit: &str) -> Result<()> {
        match self.unpublished(repo, commit) {
            None => Ok(()),
            Some(detail) => Err(Refusal::new("unpublished", detail)),
        }
    }

    /// Why `commit` is not published on this device, or `None` when one of the tool's
    /// `source.publishedRef`s contains it. The answer names every declared ref with the commit
    /// it resolves to here (or that it is absent) and the cure, so a stale remote-tracking ref
    /// reads as stale rather than as a commit nobody landed.
    pub fn unpublished(&self, repo: &Path, commit: &str) -> Option<String> {
        self.published_on(repo, commit).err()
    }

    /// Which of the tool's `source.publishedRef`s contains `commit`, so a line can say which
    /// ref made it published; else why none does ([`Self::unpublished`]). A remote-tracking ref
    /// (`refs/remotes/...`) is named first when it qualifies: it is what the shared branch
    /// carried at this device's last fetch. epr also declares the local `refs/heads/dev`
    /// (accepted by the 2026-10-24 slice A ruling, `land_accepts_either_local_or_remote_
    /// published_ref`), so a commit only this device's local dev holds still counts; a caller
    /// reads that from the ref it gets back ([`is_local_ref`]).
    ///
    /// # Errors
    ///
    /// Why `commit` is unpublished, naming each declared ref where it stands and the cure.
    pub fn published_on(&self, repo: &Path, commit: &str) -> std::result::Result<String, String> {
        let mut refs: Vec<&str> = self.config.source["publishedRef"]
            .as_array()
            .map(|refs| refs.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        // Stable: remote-tracking refs first, each group in declared order.
        refs.sort_by_key(|reference| is_local_ref(reference));
        if let Some(reference) = refs.iter().find(|reference| {
            self.git_ok(repo, &["merge-base", "--is-ancestor", commit, reference])
        }) {
            return Ok((*reference).to_owned());
        }
        if refs.is_empty() {
            return Err(format!(
                "{commit} is not contained in any publishedRef: the {} tool declares none",
                self.tool
            ));
        }
        let seen = refs
            .iter()
            .map(|reference| {
                let peeled = format!("{reference}^{{commit}}");
                match self.git(repo, &["rev-parse", "--verify", "--quiet", &peeled]) {
                    Ok(sha) => format!("{reference} at {}", sha.get(..12).unwrap_or(&sha)),
                    Err(_) => format!("{reference} absent"),
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        Err(format!(
            "{commit} is not contained in any publishedRef ({seen}); if it is on dev, the \
             remote-tracking ref is stale: brit fetch -r origin moves it (brit fetch origin dev \
             does not), else land the commit on dev"
        ))
    }
    pub(super) fn descends(&self, repo: &Path, ancestor: &str, descendant: &str) -> Result<bool> {
        if self.tool != "brit" {
            return Ok(self.git_ok(repo, &["merge-base", "--is-ancestor", ancestor, descendant]));
        }
        let dir = self.brit_git_dir(repo)?;
        let missing: Vec<_> = [ancestor, descendant]
            .into_iter()
            .filter(|sha| !self.git_ok(&dir, &["cat-file", "-e", &format!("{sha}^{{commit}}")]))
            .collect();
        if !missing.is_empty() {
            let mut args = vec!["fetch", "origin"];
            args.extend(missing);
            if !self.git_ok(&dir, &args) {
                return Err(Refusal::new(
                    "brit-fetch-failed",
                    "fetch missing brit commits with git fetch origin <sha>",
                ));
            }
        }
        Ok(self.git_ok(&dir, &["merge-base", "--is-ancestor", ancestor, descendant]))
    }
    pub(super) fn brit_git_dir(&self, repo: &Path) -> Result<PathBuf> {
        if let Some(dir) = files::env("BRIT_GIT_DIR") {
            return files::absolute(Path::new(&dir));
        }
        let common = PathBuf::from(self.git(repo, &["rev-parse", "--git-common-dir"])?);
        Ok(if common.is_absolute() {
            common
        } else {
            repo.join(common)
        }
        .join("modules/elohim/brit"))
    }
    /// Resolve the build target while reading the environment through `env`.
    pub(super) fn build_target_with(
        &self,
        repo: &Path,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<PathBuf> {
        if let Some(target) = env("CARGO_TARGET_DIR") {
            return files::absolute(Path::new(&target));
        }
        let mut spec = CommandSpec::new(
            repo.join("genesis/agentic/bin/cargo-pool")
                .to_string_lossy(),
            ["key"],
        );
        spec.cwd = Some(repo.join("elohim/eprfs"));
        let output = self.run(&spec)?;
        output
            .stdout
            .lines()
            .find_map(|l| l.strip_prefix("slot_dev="))
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| {
                Refusal::new(
                    "bootstrap-pool-unavailable",
                    "cargo-pool key did not return slot_dev",
                )
            })
    }
    pub(super) fn build_environment(
        &self,
        repo: &Path,
        target: &Path,
    ) -> BTreeMap<String, Option<String>> {
        let policy: Value =
            files::read_json(&repo.join("genesis/agentic/pool-policy.json")).unwrap_or(Value::Null);
        let mut env = BTreeMap::new();
        for project in ["*", "eprfs"] {
            if let Some(values) = policy["cargo_env_overrides"][project].as_object() {
                for (k, v) in values {
                    if let Some(v) = v.as_str() {
                        env.insert(k.clone(), Some(v.into()));
                    }
                }
            }
        }
        env.insert("RUSTFLAGS".into(), Some(String::new()));
        env.insert(
            "CARGO_TARGET_DIR".into(),
            Some(target.to_string_lossy().into()),
        );
        env
    }
}

pub(super) fn registry_credential(
    env: &dyn Fn(&str) -> Option<String>,
) -> BTreeMap<String, Option<String>> {
    let token = env("CARGO_REGISTRIES_ELOHIM_TOKEN")
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_owned())
        .or_else(|| {
            env("NPM_TOKEN")
                .filter(|s| !s.trim().is_empty())
                .map(|s| format!("Bearer {}", s.trim()))
        });
    let Some(token) = token else {
        return BTreeMap::new();
    };
    BTreeMap::from([
        ("CARGO_REGISTRIES_ELOHIM_TOKEN".into(), Some(token)),
        (
            "CARGO_REGISTRY_GLOBAL_CREDENTIAL_PROVIDERS".into(),
            Some("cargo:token".into()),
        ),
        (
            "CARGO_REGISTRIES_ELOHIM_INDEX".into(),
            Some(env("CARGO_REGISTRIES_ELOHIM_INDEX").unwrap_or_else(|| {
                "sparse+https://nexus.ethosengine.com/repository/cargo-internal/".into()
            })),
        ),
    ])
}

pub(super) fn copy_executable(source: &Path, dest: &Path) -> Result<()> {
    files::atomic_bytes(dest, &fs::read(source)?, 0o555)
}

/// Whether `reference` is a branch of this repository rather than a remote-tracking ref: what
/// it holds has not been shown to be on the shared branch.
pub fn is_local_ref(reference: &str) -> bool {
    !reference.starts_with("refs/remotes/")
}
