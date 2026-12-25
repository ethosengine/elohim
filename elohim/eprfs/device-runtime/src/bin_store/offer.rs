//! Offer the epr release a follow built here to this person's other devices.
//!
//! The gate already offers what it builds (`genesis/orchestrator/eprfs-produce.sh`). A follow
//! that built its own release runs that same script on the same build slot, so a sibling reads
//! one record shape: the custodian is this device, and the method names the toolchain. The
//! record grants no trust: a sibling still decides by its own rule whether it takes the release.
//!
//! An offer never changes the follow it comes after. It is one line for the person, and every
//! failure is that line.
use super::{
    files,
    follow_record::{sanitize_detail, sanitize_within},
    source::CommandSpec,
    Refusal, Store,
};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// The producer the gate offers its own build with, from the repository root.
const PRODUCER: &str = "genesis/orchestrator/eprfs-produce.sh";
/// The shared branch: a commit off it is one nobody else has.
const ORIGIN_DEV: &str = "refs/remotes/origin/dev";
/// How each outcome line of [`PRODUCER`] begins.
const PRODUCER_OUTCOME: &str = "[gate] epr producer put";
/// The longest a follow waits for [`PRODUCER`]; the checks before it are not counted. The build is
/// already done, so this covers a replay over fresh units and two puts; not yet measured on a slow
/// device.
const PRODUCER_BOUND: Duration = Duration::from_secs(300);
/// The longest outcome line passed on: one that names three CIDs is longer than a refusal's detail.
const OUTCOME_LIMIT: usize = 320;

/// The epr release one follow attempt compiled itself. It is carried from the build to the offer
/// and never read back from the store: a stored `gateRun` says how a release once came about, not
/// that this attempt built it.
#[derive(Debug, Clone)]
pub struct FollowBuilt {
    pub(super) cid: String,
    /// The cargo target directory it was built in.
    pub(super) target: PathBuf,
}

impl Store {
    /// After a follow, offer the release it built and landed to this person's other devices.
    /// `followed` and `built` are what [`Self::follow_noting_build`] returned. The answer is the
    /// one line to print: what was offered, or why nothing was. None when the follow landed nothing.
    pub fn offer_followed(
        &self,
        repo: &Path,
        followed: &Value,
        built: Option<&FollowBuilt>,
    ) -> Option<String> {
        let attempt = &followed["attempt"];
        if attempt["outcome"] != "landed" {
            return None;
        }
        let cid = attempt["head"].as_str().unwrap_or("unknown");
        Some(self.offer(repo, cid, built).unwrap_or_else(|why| {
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
        built: Option<&FollowBuilt>,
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
        // Bytes a sibling supplied are never this device's own build, whatever else is recorded.
        if let Some(gate) = std::iter::once(&record.provenance)
            .chain(&record.sources)
            .filter_map(|source| source.gate_run.as_deref())
            .find(|gate| gate.starts_with("sibling:"))
        {
            return Err(format!("drawn from a sibling ({gate})"));
        }
        let built = built
            .filter(|built| built.cid == cid)
            .ok_or("this follow did not build it")?;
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
        let slot = built.target.join("debug");
        if self.release_cid_of(&slot).map_err(reason)? != cid {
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
        spec.timeout = PRODUCER_BOUND;
        spec.env = self.build_environment(repo, &built.target);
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
        let said = output
            .stderr
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("it said nothing on stderr");
        // Whatever it printed before it failed, nothing says the offer is whole.
        if !output.success {
            return Err(format!("{PRODUCER} failed: {said}"));
        }
        let line = output
            .stdout
            .lines()
            .rfind(|line| line.starts_with(PRODUCER_OUTCOME))
            .ok_or_else(|| format!("{PRODUCER} named no outcome: {said}"))?
            .trim_start_matches("[gate] ")
            .replace("; gate remains green", "");
        Ok(sanitize_within(&line, OUTCOME_LIMIT))
    }
}

/// The registry credentials a build here can carry, named even when this process holds none.
const REGISTRY_CREDENTIALS: [&str; 2] = ["CARGO_REGISTRIES_ELOHIM_TOKEN", "NPM_TOKEN"];

/// Every credential of this process, removed for the producer: it writes each `CARGO_*` and `RUST*`
/// value it sees into the method record, which this person's other devices may read.
fn withheld_credentials() -> impl Iterator<Item = (String, Option<String>)> {
    let inherited = std::env::vars_os().filter_map(|(name, value)| {
        let name = name.into_string().ok()?;
        is_credential(&name, &value.to_string_lossy()).then_some(name)
    });
    REGISTRY_CREDENTIALS
        .into_iter()
        .map(str::to_owned)
        .chain(inherited)
        .map(|name| (name, None))
}

/// Whether the variable hands cargo, rustup or npm a credential: by its name, or as user
/// information in an address it holds. The producer of this commit keeps only the names it lists;
/// an older one records every name, so the known forms are removed here too.
pub(super) fn is_credential(name: &str, value: &str) -> bool {
    let has_user = |rest: &str| {
        let authority = rest.split(['/', '?', '#']).next();
        authority.is_some_and(|authority| authority.contains('@'))
    };
    REGISTRY_CREDENTIALS.contains(&name)
        || ((name.starts_with("CARGO_") || name.starts_with("RUST"))
            && (["TOKEN", "CREDENTIAL", "SECRET", "PASSWORD"]
                .into_iter()
                .any(|word| name.contains(word))
                || value.split("://").skip(1).any(has_user)))
}

/// A refusal as the reason inside one line.
fn reason(refusal: Refusal) -> String {
    format!("{}: {}", refusal.kind, refusal.detail)
}
