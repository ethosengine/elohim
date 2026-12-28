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
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The producer the gate offers its own build with, from the repository root.
const PRODUCER: &str = "genesis/orchestrator/eprfs-produce.sh";
/// The shared branch: a commit off it is one nobody else has.
const ORIGIN_DEV: &str = "refs/remotes/origin/dev";
/// The scripts a producer is made of, from the repository root.
const PRODUCER_DIR: &str = "genesis/orchestrator";
/// The line by which [`PRODUCER`] says what it keeps: each put names its bytes, the method holds
/// only the listed `CARGO_*` and `RUST*` variables, an offline device stays offline, and the build
/// is described under the fixed PATH. An older producer writes every `CARGO_*` value it sees,
/// credentials included, into the method record. Raise the number in both when one of these changes.
const PRODUCER_PROTOCOL: &str = "PRODUCER_PROTOCOL=2";
/// How each outcome line of [`PRODUCER`] begins.
const PRODUCER_OUTCOME: &str = "[gate] epr producer put";
/// The time an offer has, from its first check: [`PRODUCER`] gets what the checks leave of it. A
/// restart that was put off until this process ends gives up after 600 s (`DEFERRED_WAIT`). The
/// build is already done, so this covers a replay over fresh units and two puts; not yet measured
/// on a slow device.
const OFFER_BOUND: Duration = Duration::from_secs(300);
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
        let started = Instant::now();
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
        // epr's sources do not include the producer, so the check above does not see an edit of it.
        if !self.git_ok(repo, &["diff", "--quiet", commit, "--", PRODUCER_DIR]) {
            return Err(format!("{PRODUCER_DIR} is not as {commit} has it"));
        }
        // A follow can land a commit whose producer is older than this binary.
        if !fs::read_to_string(&script)
            .is_ok_and(|text| text.lines().any(|line| line == PRODUCER_PROTOCOL))
        {
            return Err(format!(
                "{PRODUCER} of this commit does not say {PRODUCER_PROTOCOL}"
            ));
        }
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
        spec.env = self.build_environment(repo, &built.target);
        let epr = self.artifact(cid).map_err(reason)?.join("epr");
        spec.env.insert(
            "EPR_PRODUCER_BIN".into(),
            Some(epr.to_string_lossy().into_owned()),
        );
        spec.timeout = time_left(started.elapsed())?;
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

/// What is left of [`OFFER_BOUND`] once the checks have taken `spent`.
pub(super) fn time_left(spent: Duration) -> std::result::Result<Duration, String> {
    OFFER_BOUND
        .checked_sub(spent)
        .filter(|left| !left.is_zero())
        .ok_or_else(|| {
            format!(
                "its checks alone took {}s of the {}s an offer has",
                spent.as_secs(),
                OFFER_BOUND.as_secs()
            )
        })
}

/// A refusal as the reason inside one line.
fn reason(refusal: Refusal) -> String {
    format!("{}: {}", refusal.kind, refusal.detail)
}
