//! Offer the epr release a follow built here to this person's other devices.
//!
//! The gate already offers what it builds (`genesis/orchestrator/eprfs-produce.sh`). A follow
//! that built its own release runs that same script on the same build slot, so a sibling reads
//! one record shape: the custodian is this device, and the method names the toolchain. The
//! record grants no trust: a sibling still decides by its own rule whether it takes the release.
//!
//! An offer never changes the follow it comes after. It is one line for the person, and every
//! failure is that line.
use super::{files, follow_record::sanitize_detail, source::CommandSpec, Refusal, Store};
use serde_json::{json, Value};
use std::{path::Path, time::Duration};

/// The producer the gate offers its own build with, from the repository root.
const PRODUCER: &str = "genesis/orchestrator/eprfs-produce.sh";
/// The shared branch: a commit off it is one nobody else has.
const ORIGIN_DEV: &str = "refs/remotes/origin/dev";
/// How each outcome line of [`PRODUCER`] begins.
const PRODUCER_OUTCOME: &str = "[gate] epr producer put";
/// The longest a follow waits for its offer. The build is already done, so this covers a replay
/// over fresh units and two puts; not yet measured on a slow device.
const OFFER_BOUND: Duration = Duration::from_secs(300);
/// The `gateRun` of a release that `Store::build_release` built for a follow: an ordinary one,
/// and one that asked its siblings first (`Store::with_peer_first`).
const FOLLOW_BUILDS: [&str; 2] = ["follow", "local-locked-build"];

impl Store {
    /// After a follow, offer the release it built and landed to this person's other devices.
    /// `followed` is what the follow returned. The answer is the one line to print: what was
    /// offered, or why nothing was. None when the follow landed nothing.
    pub fn offer_followed(&self, repo: &Path, followed: &Value) -> Option<String> {
        self.offer_followed_with(repo, followed, &files::env)
    }

    /// [`Self::offer_followed`], reading the environment through `env`.
    pub(super) fn offer_followed_with(
        &self,
        repo: &Path,
        followed: &Value,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Option<String> {
        let attempt = &followed["attempt"];
        if attempt["outcome"] != "landed" {
            return None;
        }
        let cid = attempt["head"].as_str().unwrap_or("unknown");
        Some(self.offer(repo, cid, env).unwrap_or_else(|why| {
            format!(
                "{} release {cid} not offered to this person's other devices: {}",
                self.tool,
                sanitize_detail(&why)
            )
        }))
    }

    /// Run the producer on the landed release `cid`, or say why it is not this device's to offer.
    fn offer(
        &self,
        repo: &Path,
        cid: &str,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> std::result::Result<String, String> {
        if self.tool != "epr" {
            return Err("a follow offers only epr".into());
        }
        // The head moves only after the release passed its health check.
        let landed: Value =
            files::read_json(&self.root.join("current.json")).unwrap_or(Value::Null);
        if landed["cid"] != cid {
            return Err("it is no longer this device's head".into());
        }
        let commit = landed["commit"]
            .as_str()
            .ok_or("the device head names no commit")?;
        let record = self.record(cid).ok_or("its release record is unreadable")?;
        let sources = || std::iter::once(&record.provenance).chain(&record.sources);
        // Bytes a sibling supplied are never this device's own build, whatever else is recorded.
        if let Some(gate) = sources()
            .filter_map(|source| source.gate_run.as_deref())
            .find(|gate| gate.starts_with("sibling:"))
        {
            return Err(format!("drawn from a sibling ({gate})"));
        }
        let built_here = sources().any(|source| {
            source.source_commit == commit
                && source.tree_clean
                && source
                    .gate_run
                    .as_deref()
                    .is_some_and(|gate| FOLLOW_BUILDS.contains(&gate))
        });
        if !built_here {
            let gate = record
                .source(commit)
                .and_then(|source| source.gate_run.as_deref())
                .unwrap_or("none");
            return Err(format!(
                "no follow built it from a clean {commit} (gateRun {gate})"
            ));
        }
        // epr also lands from a local dev branch; only the shared branch is offered.
        if !self.git_ok(repo, &["merge-base", "--is-ancestor", commit, ORIGIN_DEV]) {
            return Err(format!(
                "{commit} is not on origin/dev as this checkout last fetched it"
            ));
        }
        let state = self.source_state(repo).map_err(reason)?;
        if state["clean"] != true || state["head"] != commit {
            return Err(format!("the checkout is no longer a clean {commit}"));
        }
        let target = self.build_target_with(repo, env).map_err(reason)?;
        if self.release_cid_of(&target.join("debug")).map_err(reason)? != cid {
            return Err("the build slot no longer holds these bytes".into());
        }
        let release = json!({"cid": cid, "bins": record.bins}).to_string();
        let script = repo.join(PRODUCER);
        let mut spec = CommandSpec::new(
            "bash",
            [
                script.to_string_lossy().as_ref(),
                commit,
                "true",
                release.as_str(),
            ],
        );
        spec.cwd = Some(repo.into());
        spec.timeout = OFFER_BOUND;
        spec.env = self.build_environment(repo, &target);
        spec.env.extend(withheld_credentials());
        let epr = self.artifact(cid).map_err(reason)?.join("epr");
        spec.env.insert(
            "EPR_PRODUCER_BIN".into(),
            Some(epr.to_string_lossy().into_owned()),
        );
        let output = self.run(&spec).map_err(|refusal| {
            // The producer runs each put under `timeout`, in a process group of its own that the
            // runner's kill does not reach.
            let unfinished = if refusal.kind == "command-timeout" {
                "; a put already started may still finish"
            } else {
                ""
            };
            format!("{}{unfinished}", reason(refusal))
        })?;
        let Some(line) = output
            .stdout
            .lines()
            .rfind(|line| line.starts_with(PRODUCER_OUTCOME))
        else {
            let said = output.stderr.lines().find(|line| !line.trim().is_empty());
            return Err(format!(
                "{PRODUCER} named no outcome: {}",
                said.unwrap_or("it printed nothing")
            ));
        };
        Ok(line
            .trim_start_matches("[gate] ")
            .replace("; gate remains green", ""))
    }
}

/// The registry credentials a build here can carry, named even when this process holds none.
const REGISTRY_CREDENTIALS: [&str; 2] = ["CARGO_REGISTRIES_ELOHIM_TOKEN", "NPM_TOKEN"];

/// Every credential of this process, removed for the producer: it writes each `CARGO_*` value it
/// sees into the method record, which this person's other devices may read.
fn withheld_credentials() -> impl Iterator<Item = (String, Option<String>)> {
    let inherited = std::env::vars_os()
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(|name| is_credential(name));
    REGISTRY_CREDENTIALS
        .into_iter()
        .map(str::to_owned)
        .chain(inherited)
        .map(|name| (name, None))
}

/// Whether `name` is a variable that hands cargo or npm a credential.
pub(super) fn is_credential(name: &str) -> bool {
    REGISTRY_CREDENTIALS.contains(&name)
        || (name.starts_with("CARGO_")
            && ["TOKEN", "CREDENTIAL", "SECRET"]
                .into_iter()
                .any(|word| name.contains(word)))
}

/// A refusal as the reason inside one line.
fn reason(refusal: Refusal) -> String {
    format!("{}: {}", refusal.kind, refusal.detail)
}
