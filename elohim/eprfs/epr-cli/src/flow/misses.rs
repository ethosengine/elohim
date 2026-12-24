//! Read open landing-gate misses from local and admitted crossing flow records, then decide which
//! ones are still offerable. Settling by landing requires the miss commit and its fetched
//! `refs/remotes/origin/*` integration ref to exist in the local Git repository. A device that has
//! not fetched the ref, does not have the commit, or cannot run the Git probe keeps offering the
//! miss until that ancestry can be established (or its wait expires).

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use cid::Cid;
use elohim_epr_rea::{atom_cid, FlowEvent, FlowRecord};
use serde::Serialize;

use super::via_device;

pub(crate) const LANDING_MEASURE: &str = "dev-landing@1";
const GATE_VERDICT_MEASURE: &str = "gate-verdict@1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenMiss {
    pub intent: String,
    pub event: String,
    pub announcer: Option<String>,
    pub change: String,
    pub commit: String,
    pub git_ref: String,
    pub project: String,
    pub closure: String,
    pub p90_s: Option<u64>,
    pub wait_until: Option<u64>,
    pub at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Landing {
    Landed,
    NotLanded,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettledMiss {
    pub miss: OpenMiss,
    pub by: SettledBy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SettledBy {
    Landing,
    WaitUntil,
}

/// The fetched integration refs a miss's commit lands on. A miss's own `git_ref` is never one: a
/// hand-over pushes its commit to a `self/` ref at once, which is exactly when the lander wants it
/// carried, so landing there would settle every hand-over miss the moment it is posted.
pub(crate) const INTEGRATION_REFS: [&str; 2] =
    ["refs/remotes/origin/dev", "refs/remotes/origin/main"];

/// The integration refs this repository has not fetched.
pub(crate) fn absent_integration_refs(root: &Path) -> Vec<&'static str> {
    INTEGRATION_REFS
        .into_iter()
        .filter(|reference| git_ref_is_absent(root, reference))
        .collect()
}

#[cfg(test)]
thread_local! {
    /// Git processes this module has spawned on the current thread, for the row 179 tests.
    static GIT_SPAWNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Count one Git spawn in tests; nothing in a build.
fn count_git_spawn() {
    #[cfg(test)]
    GIT_SPAWNS.with(|spawns| spawns.set(spawns.get() + 1));
}

pub(crate) fn git_landing_status(root: &Path, commit: &str, remote_ref: &str) -> Landing {
    count_git_spawn();
    let output = crate::process::build_command(
        "git",
        &["merge-base", "--is-ancestor", commit, remote_ref],
        root,
        &[("GIT_NO_LAZY_FETCH", "1")],
    )
    .output();
    match output.ok().and_then(|output| output.status.code()) {
        Some(0) => Landing::Landed,
        Some(1) => Landing::NotLanded,
        _ => Landing::Unknown,
    }
}

pub(crate) fn git_ref_is_absent(root: &Path, reference: &str) -> bool {
    count_git_spawn();
    crate::process::build_command(
        "git",
        &["show-ref", "--verify", "--quiet", reference],
        root,
        &[("GIT_NO_LAZY_FETCH", "1")],
    )
    .status()
    .ok()
    .and_then(|status| status.code())
        == Some(1)
}

/// Probe whether a miss's commit is an ancestor of a fetched integration ref (`INTEGRATION_REFS`),
/// caching one answer per commit. Landed on either ref is `Landed`; not an ancestor of any fetched
/// one is `NotLanded`; neither ref fetched, or every probe failing, is `Unknown`.
///
/// Backlog row 179: one `git merge-base --is-ancestor` per commit cost a shallow clone ~100 ms
/// each (234 spawns, ~23 s). The probe now spawns a fixed number of Git processes whatever the
/// number of misses: one `git rev-list` over the fetched refs names every landed commit, and one
/// `git cat-file --batch-check` resolves each miss's commit, so a missing commit or a non-commit
/// stays `Unknown` exactly as `merge-base`'s exit 128 did. Both start on the first uncached call.
pub(crate) fn landing_probe(root: &Path) -> impl Fn(&OpenMiss) -> Landing + '_ {
    landing_probe_with(root, absent_integration_refs(root))
}

/// `landing_probe` for a caller that has already read which integration refs are absent, so the
/// `show-ref` checks run once per command.
pub(crate) fn landing_probe_with<'a>(
    root: &'a Path,
    absent: Vec<&'static str>,
) -> impl Fn(&OpenMiss) -> Landing + 'a {
    let cache = RefCell::new(BTreeMap::<String, Landing>::new());
    let present: Vec<&'static str> = INTEGRATION_REFS
        .into_iter()
        .filter(|reference| !absent.contains(reference))
        .collect();
    let landed = OnceCell::<Option<BTreeSet<String>>>::new();
    let resolver = RefCell::new(None::<CommitResolver>);
    move |miss: &OpenMiss| {
        if let Some(cached) = cache.borrow().get(&miss.commit).copied() {
            return cached;
        }
        // Only a full object ID reaches Git (ruling, row 179 review): an abbreviation, a ref
        // name, whitespace or a NUL would be resolved or truncated by the batch, not refused.
        let status = if present.is_empty() || !is_full_object_id(&miss.commit) {
            Landing::Unknown
        } else {
            match landed.get_or_init(|| landed_commits(root, &present)) {
                None => Landing::Unknown,
                Some(landed) => {
                    let mut resolver = resolver.borrow_mut();
                    let resolver = resolver.get_or_insert_with(|| CommitResolver::spawn(root));
                    match resolver.resolve(&miss.commit) {
                        Some(full) if landed.contains(&full) => Landing::Landed,
                        Some(_) => Landing::NotLanded,
                        None => Landing::Unknown,
                    }
                }
            }
        };
        cache.borrow_mut().insert(miss.commit.clone(), status);
        status
    }
}

/// Every commit reachable from the fetched integration refs, from one `git rev-list`; `None` when
/// Git fails, which leaves every probe `Unknown` as a failing `merge-base` did.
fn landed_commits(root: &Path, present: &[&str]) -> Option<BTreeSet<String>> {
    let mut args = vec!["rev-list"];
    args.extend_from_slice(present);
    count_git_spawn();
    let output = crate::process::build_command("git", &args, root, &[("GIT_NO_LAZY_FETCH", "1")])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_owned)
            .collect(),
    )
}

/// A full object ID as every miss writer records it (`intend::validate_oid`): 40 or 64 lowercase hex.
pub(crate) fn is_full_object_id(name: &str) -> bool {
    matches!(name.len(), 40 | 64) && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// One `git cat-file --batch-check` held open for the probe's life: each query peels a name to its
/// commit and answers its full object ID, or `None` when it names no commit or Git has failed.
struct CommitResolver {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
}

impl CommitResolver {
    fn spawn(root: &Path) -> Self {
        count_git_spawn();
        let child = crate::process::build_command(
            "git",
            &["cat-file", "--batch-check=%(objectname) %(objecttype)"],
            root,
            &[("GIT_NO_LAZY_FETCH", "1")],
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok();
        let mut resolver = Self {
            child,
            stdin: None,
            stdout: None,
        };
        if let Some(child) = resolver.child.as_mut() {
            resolver.stdin = child.stdin.take();
            resolver.stdout = child.stdout.take().map(BufReader::new);
        }
        resolver
    }

    fn resolve(&mut self, name: &str) -> Option<String> {
        // Defence in depth: the probe already refuses any name that is not a full object ID.
        if !is_full_object_id(name) {
            return None;
        }
        let answer = self.query(name);
        if answer.is_none() {
            self.close();
        }
        answer.flatten()
    }

    /// `Some(answer)` while the batch process is in step; `None` once it has failed.
    fn query(&mut self, name: &str) -> Option<Option<String>> {
        let stdin = self.stdin.as_mut()?;
        writeln!(stdin, "{name}^{{commit}}").ok()?;
        stdin.flush().ok()?;
        let mut line = String::new();
        if self.stdout.as_mut()?.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let mut fields = line.trim_end().split(' ');
        Some(match (fields.next(), fields.next(), fields.next()) {
            (Some(id), Some("commit"), None) => Some(id.to_owned()),
            _ => None,
        })
    }

    fn close(&mut self) {
        self.stdin = None;
        self.stdout = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for CommitResolver {
    fn drop(&mut self) {
        // Closing stdin ends the batch; wait so no Git process outlives the probe.
        self.stdin = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
        }
    }
}

type MissKey = (Option<String>, String, String, String);
type IntentKey = (Option<String>, String);
type ChangeKey = (Option<String>, String);

/// Project every miss that remains open after folding the supplied records.
pub fn open_misses(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
) -> Vec<OpenMiss> {
    open_misses_with(records, admits, me, Reposts::UpdateEstimates)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reposts {
    UpdateEstimates,
    LatestPosting,
}

/// A pre-claim proposal names one immutable posting. If a later event reposts the same project
/// and closure on the same intent, that inspection must take all fields from the latest event.
pub(super) fn open_misses_with(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    reposts: Reposts,
) -> Vec<OpenMiss> {
    fold_requests(records, admits, me, reposts, |_, _| {})
        .into_iter()
        .filter_map(|(miss, open)| open.then_some(miss))
        .collect()
}

/// Whether `project` is a measurement. The list lives with the writer of its signed results; a
/// build without that writer knows no measurement.
pub(crate) fn is_measure(project: &str) -> bool {
    #[cfg(feature = "peer")]
    return crate::artifact::gate_produce::is_measure(project);
    #[cfg(not(feature = "peer"))]
    {
        let _ = project;
        false
    }
}

/// A measurement's results, each tied to the one ask it answers: the verdict names a carry claim
/// (`env:carry`), and the same device's claim names the miss event.
#[derive(Default)]
struct MeasureAnswers {
    /// Each claim's (commitment, project, closure), its device and the miss event it names.
    claims: BTreeSet<([String; 3], Option<String>, String)>,
    /// Each result's (carry, project, closure) and its device.
    results: BTreeSet<([String; 3], Option<String>)>,
}

impl MeasureAnswers {
    fn key(event: &FlowEvent, carry: &str) -> Option<[String; 3]> {
        Some([
            one_slot(event, carry)?.to_string(),
            one_slot(event, "env:project=")?.to_string(),
            one_slot(event, "env:closure=")?.to_string(),
        ])
    }

    fn claim(&mut self, event: &FlowEvent, device: Option<String>) {
        if let (Some(key), Some(miss)) = (
            Self::key(event, "env:commitment="),
            one_slot(event, "env:miss="),
        ) {
            self.claims.insert((key, device, miss.to_string()));
        }
    }

    fn result(&mut self, event: &FlowEvent, device: Option<String>) {
        if let Some(key) = Self::key(event, "env:carry=") {
            self.results.insert((key, device));
        }
    }

    /// The (miss event, project, closure) of every ask that has its own result.
    fn answered(self) -> BTreeSet<(String, String, String)> {
        let Self { claims, results } = self;
        claims
            .into_iter()
            .filter_map(|(key, device, miss)| {
                let answer = (key, device);
                results.contains(&answer).then(|| {
                    let [_, project, closure] = answer.0;
                    (miss, project, closure)
                })
            })
            .collect()
    }
}

// The same lifecycle serves the carrier and the historical station read. A gate's verdict closes
// every request for its project and closure, including a red verdict. A measurement's result closes
// only the ask it answers, so the same commit can be measured again. Neither establishes reuse or
// acceptance.
fn fold_requests(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    reposts: Reposts,
    mut on_verdict: impl FnMut(&(String, String), &Cid),
) -> Vec<(OpenMiss, bool)> {
    let mut misses = BTreeMap::<MissKey, OpenMiss>::new();
    let mut seen_events = BTreeSet::new();
    let mut verdicts = BTreeSet::<(String, String)>::new();
    let mut measures = MeasureAnswers::default();
    let mut own_asks = BTreeMap::<String, &FlowEvent>::new();
    let mut settled = BTreeSet::<IntentKey>::new();
    let mut settled_changes = BTreeSet::<ChangeKey>::new();
    let mut changed_intents = BTreeSet::<IntentKey>::new();
    let mut latest_misses = BTreeMap::<ChangeKey, String>::new();
    let mut intents = BTreeMap::<IntentKey, Option<String>>::new();

    for (cid, record) in records {
        match record {
            FlowRecord::Intent(intent) => {
                let slots = &intent.resource_spec.classified_as;
                if slots.first().map(String::as_str) == Some("dev-landing:intent") {
                    intents.insert(
                        (None, cid.to_string()),
                        one_value(slots.iter().map(String::as_str), "supersedes:")
                            .map(str::to_string),
                    );
                }
            }
            FlowRecord::Event(event) => {
                let Some(announcer) = eligible_announcer(event, admits, me) else {
                    continue;
                };
                let measure = one_slot(event, "measure:");
                let kind = one_slot(event, "reason:");
                if measure == Some(GATE_VERDICT_MEASURE) && kind == Some("verdict") {
                    let env = event_env(event);
                    if let (Some(project), Some(closure)) = (env.get("project"), env.get("closure"))
                    {
                        let key = ((*project).to_string(), (*closure).to_string());
                        on_verdict(&key, cid);
                        verdicts.insert(key);
                        measures.result(event, announcer);
                    }
                    continue;
                }
                if measure != Some(LANDING_MEASURE) {
                    continue;
                }
                let intent = event.resource.to_string();
                match kind {
                    Some("misses") if seen_events.insert(*cid) => {
                        let env = event_env(event);
                        // Row 179 review: a record whose commit is not a full object ID is not a
                        // miss. Our writers refuse one; older binaries or other devices may not,
                        // and the landing probe could only ever call it Unknown.
                        if !env
                            .get("commit")
                            .is_some_and(|commit| is_full_object_id(commit))
                        {
                            continue;
                        }
                        if let Some(change) = env.get("change") {
                            let key = (announcer.clone(), (*change).to_string());
                            if let Some(prior) = latest_misses.insert(key, intent.clone()) {
                                if prior != intent {
                                    changed_intents.insert((announcer.clone(), prior));
                                }
                            }
                        }
                        if announcer.is_none() {
                            own_asks.insert(cid.to_string(), event);
                        }
                        collect_misses(&mut misses, cid, event, announcer, &intent, reposts);
                    }
                    Some("landed") => {
                        let env = event_env(event);
                        if let Some(change) = env.get("change") {
                            settled_changes.insert((announcer.clone(), (*change).to_string()));
                        }
                        settled.insert((announcer, intent));
                    }
                    Some("carry") => measures.claim(event, announcer),
                    Some("withdraw" | "dismiss") => {
                        settled.insert((announcer, intent));
                    }
                    Some("intent") => {
                        let env = event_env(event);
                        intents.insert(
                            (announcer, intent),
                            env.get("supersedes").map(|value| (*value).to_string()),
                        );
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    let superseded = live_superseded(&intents, &settled);
    let answered = measures.answered();
    misses
        .into_iter()
        .map(|((announcer, intent, project, closure), miss)| {
            let has_result = if is_measure(&project) {
                let folded = || folded_id(own_asks.get(&miss.event)?, me?);
                answered.contains(&(miss.event.clone(), project.clone(), closure.clone()))
                    || folded().is_some_and(|id| answered.contains(&(id, project, closure)))
            } else {
                verdicts.contains(&(project, closure))
            };
            let open = !has_result
                && !settled.contains(&(announcer.clone(), intent.clone()))
                && !superseded.contains(&(announcer.clone(), intent.clone()))
                && !settled_changes.contains(&(announcer.clone(), miss.change.clone()))
                && !changed_intents.contains(&(announcer, intent));
            (miss, open)
        })
        .collect()
}

/// Attribution from the report on this device. Abbreviated hashes, coincident times and
/// session names cannot bind a request to a station.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StationEvidence {
    /// Only the announcing store sees the commit in the underlying report.
    #[serde(rename = "commitBasis")]
    pub commit_basis: &'static str,
    pub address: String,
    pub commitment: String,
    pub fulfillment: String,
}

pub(crate) fn station_evidence(
    records: &[(Cid, FlowRecord)],
) -> BTreeMap<String, Vec<StationEvidence>> {
    let mut index = BTreeMap::<String, Vec<StationEvidence>>::new();
    let mut reader = super::station_crossing::Reader::default();
    for (cid, record) in records {
        let Some(link) = reader.read(cid, record) else {
            continue;
        };
        let FlowRecord::Event(event) = record else {
            continue;
        };
        if link.kind != "fulfil" {
            continue;
        }
        for commit in event
            .classified_as
            .iter()
            .filter_map(|s| s.strip_prefix("commit:"))
            .filter(|s| is_full_object_id(s))
        {
            let row = StationEvidence {
                commit_basis: "local-report",
                address: link.address.clone(),
                commitment: link.commitment.to_string(),
                fulfillment: cid.to_string(),
            };
            let links = index.entry(commit.to_owned()).or_default();
            if !links.contains(&row) {
                links.push(row);
            }
        }
    }
    index
}

/// A conflicting attribution stays ambiguous regardless of replay order.
#[derive(Default)]
pub(super) struct Reports(BTreeMap<(String, String), Option<StationEvidence>>);

impl Reports {
    pub(super) fn record(&mut self, device: &str, row: StationEvidence) {
        self.0
            .entry((device.to_owned(), row.fulfillment.clone()))
            .and_modify(|prior| {
                if prior.as_ref() != Some(&row) {
                    *prior = None
                }
            })
            .or_insert(Some(row));
    }
}

pub(crate) struct RequestLinks {
    local: BTreeMap<String, Vec<StationEvidence>>,
    remote: BTreeMap<String, Vec<StationEvidence>>,
}

impl RequestLinks {
    pub(super) fn build(records: &[(Cid, FlowRecord)], load: impl FnOnce() -> Reports) -> Self {
        let mut remote = BTreeMap::new();
        let reports = std::cell::LazyCell::new(load);
        for (cid, record) in records {
            let FlowRecord::Event(event) = record else {
                continue;
            };
            let Some(device) = one_slot(event, "via:") else {
                continue;
            };
            let Some(raw) = one_slot(event, "env:station_fulfillments=") else {
                continue;
            };
            if one_slot(event, "measure:") != Some(LANDING_MEASURE)
                || one_slot(event, "reason:") != Some("misses")
                || !one_slot(event, "env:commit=").is_some_and(is_full_object_id)
            {
                continue;
            }
            let ids: Vec<_> = raw.split(',').collect();
            if !ids.windows(2).all(|w| w[0] < w[1])
                || ids.iter().any(|id| id.parse::<Cid>().is_err())
            {
                continue;
            }
            let links: Option<Vec<_>> = ids
                .into_iter()
                .map(|id| reports.0.get(&(device.to_owned(), id.to_owned()))?.clone())
                .collect();
            // An incomplete fold must not look like a complete attribution.
            if let Some(links) = links {
                remote.insert(cid.to_string(), links);
            }
        }
        Self {
            local: station_evidence(records),
            remote,
        }
    }

    pub(crate) fn for_miss(&self, miss: &OpenMiss) -> Vec<StationEvidence> {
        if miss.announcer.is_some() {
            self.remote.get(&miss.event)
        } else {
            self.local.get(&miss.commit)
        }
        .cloned()
        .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct VerificationRequest {
    pub miss: OpenMiss,
    pub pending: bool,
    pub stations: Vec<StationEvidence>,
    /// Observed verdict event CIDs. Only gate admission can authorize reuse.
    pub verdicts: Vec<String>,
}

/// Derive from ledger bytes even when no requesting process or worktree survives.
pub fn verification_requests(
    root: &Path,
    records: &[(Cid, FlowRecord)],
) -> Vec<VerificationRequest> {
    requests_with_reports(root, records, || {
        super::station_crossing::posted_reports(root).unwrap_or_default()
    })
}

pub(super) fn requests_with_reports(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    load: impl FnOnce() -> Reports,
) -> Vec<VerificationRequest> {
    #[cfg(feature = "peer")]
    let fold = super::carry::DeviceFold::read(root);
    #[cfg(feature = "peer")]
    let (me, admits) = (fold.me.as_deref(), |device: &str| fold.admits(device));
    #[cfg(not(feature = "peer"))]
    let (me, admits) = (None, |_: &str| false);
    let probe = OnceCell::new();
    requests_with(
        records,
        &admits,
        me,
        &|miss| probe.get_or_init(|| landing_probe(root))(miss),
        super::arrival::now(),
        load,
    )
}

pub(super) fn requests_with(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    landed: &dyn Fn(&OpenMiss) -> Landing,
    now: u64,
    load: impl FnOnce() -> Reports,
) -> Vec<VerificationRequest> {
    let mut events = BTreeMap::<_, BTreeSet<String>>::new();
    let rows = fold_requests(records, admits, me, Reposts::UpdateEstimates, |key, cid| {
        events
            .entry(key.clone())
            .or_default()
            .insert(cid.to_string());
    });
    if rows.is_empty() {
        return vec![];
    }
    let stations = RequestLinks::build(records, load);
    rows.into_iter()
        .map(|(miss, open)| {
            let pending = open
                && !offerable_misses(vec![miss.clone()], landed, now)
                    .0
                    .is_empty();
            VerificationRequest {
                pending,
                stations: stations.for_miss(&miss),
                verdicts: events
                    .get(&(miss.project.clone(), miss.closure.clone()))
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect(),
                miss,
            }
        })
        .collect()
}

/// Partition open misses into offers and settlements visible only to this read.
///
/// `landed` must establish ancestry from repository-local Git state. In normal use that means
/// `git merge-base --is-ancestor <commit> refs/remotes/origin/<branch>` after the device has
/// fetched. [`Landing::Unknown`] deliberately leaves the miss offered: an absent fetched ref, an
/// unknown commit, or a Git failure is uncertainty rather than evidence that the miss landed.
/// A stale fetch can likewise leave an already-landed miss offered until the device fetches again.
/// Landing takes precedence when both landing and `wait_until` settle a miss.
pub fn offerable_misses(
    misses: Vec<OpenMiss>,
    landed: &dyn Fn(&OpenMiss) -> Landing,
    now_s: u64,
) -> (Vec<OpenMiss>, Vec<SettledMiss>) {
    let mut offered = Vec::new();
    let mut settled = Vec::new();
    for miss in misses {
        let by = match landed(&miss) {
            Landing::Landed => Some(SettledBy::Landing),
            Landing::NotLanded | Landing::Unknown
                if miss
                    .wait_until
                    .is_some_and(|wait_until| now_s >= wait_until) =>
            {
                Some(SettledBy::WaitUntil)
            }
            Landing::NotLanded | Landing::Unknown => None,
        };
        if let Some(by) = by {
            settled.push(SettledMiss { miss, by });
        } else {
            offered.push(miss);
        }
    }
    (offered, settled)
}

/// Whether the miss `(intent, project, closure)` is settled, by exactly the rule `open_misses`
/// folds: a miss is settled when no open miss names it. A miss no event ever posted is settled
/// too, since there is nothing open to carry. The carry claim calls this, so a carry and a miss
/// settle by one rule.
pub(crate) fn miss_settled(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    intent: &str,
    project: &str,
    closure: &str,
) -> bool {
    !open_misses(records, admits, me)
        .iter()
        .any(|miss| miss.intent == intent && miss.project == project && miss.closure == closure)
}

/// Every ref a miss for `(project, closure)` at `commit` was posted on, read from this device's own
/// misses events and those folded from devices `admits` admits, settled or not: the ref a carried
/// verdict's grant must cover is the miss's, never the landing's.
pub(crate) fn miss_refs(
    records: &[(Cid, FlowRecord)],
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
    project: &str,
    closure: &str,
    commit: &str,
) -> BTreeSet<String> {
    records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event) => Some(event),
            _ => None,
        })
        .filter(|event| eligible_announcer(event, admits, me).is_some())
        .filter(|event| {
            one_slot(event, "measure:") == Some(LANDING_MEASURE)
                && one_slot(event, "reason:") == Some("misses")
        })
        .filter_map(|event| {
            let env = event_env(event);
            let named = env.get("commit") == Some(&commit)
                && joined_pairs(env.get("miss")?)
                    .get(project)
                    .is_some_and(|value| value == closure);
            if !named {
                return None;
            }
            env.get("ref").map(|value| (*value).to_string())
        })
        .collect()
}

/// The id by which a sibling names this device's own `event`: its folded copy carries `via:<me>`,
/// so it has another id. `None` for an event another device wrote.
pub(crate) fn folded_id(event: &FlowEvent, me: &str) -> Option<String> {
    if via_device(event).is_some() {
        return None;
    }
    let mut folded = event.clone();
    folded.classified_as.push(format!("via:{me}"));
    Some(atom_cid(&folded).ok()?.to_string())
}

fn eligible_announcer(
    event: &FlowEvent,
    admits: &dyn Fn(&str) -> bool,
    me: Option<&str>,
) -> Option<Option<String>> {
    match via_device(event) {
        Some(writer) if me == Some(writer) || !admits(writer) => None,
        Some(writer) => Some(Some(writer.to_string())),
        None => Some(None),
    }
}

fn collect_misses(
    misses: &mut BTreeMap<MissKey, OpenMiss>,
    cid: &Cid,
    event: &FlowEvent,
    announcer: Option<String>,
    intent: &str,
    reposts: Reposts,
) {
    let env = event_env(event);
    let (Some(change), Some(commit), Some(git_ref), Some(raw_misses)) = (
        env.get("change"),
        env.get("commit"),
        env.get("ref"),
        env.get("miss"),
    ) else {
        return;
    };
    let p90 = joined_pairs(env.get("p90").copied().unwrap_or_default());
    let wait_until = env.get("wait_until").and_then(|value| value.parse().ok());
    let at = env.get("at").map(|value| (*value).to_string());
    for (project, closure) in joined_pairs(raw_misses) {
        let key = (
            announcer.clone(),
            intent.to_string(),
            project.clone(),
            closure.clone(),
        );
        let p90_s = p90.get(&project).and_then(|value| value.parse().ok());
        if let Some(existing) = misses
            .get_mut(&key)
            .filter(|_| reposts == Reposts::UpdateEstimates)
        {
            if p90_s.is_some() {
                existing.p90_s = p90_s;
            }
            if wait_until.is_some() {
                existing.wait_until = wait_until;
            }
            continue;
        }
        misses.insert(
            key,
            OpenMiss {
                intent: intent.to_string(),
                event: cid.to_string(),
                announcer: announcer.clone(),
                change: (*change).to_string(),
                commit: (*commit).to_string(),
                git_ref: (*git_ref).to_string(),
                project,
                closure,
                p90_s,
                wait_until,
                at: at.clone(),
            },
        );
    }
}

fn live_superseded(
    intents: &BTreeMap<IntentKey, Option<String>>,
    settled: &BTreeSet<IntentKey>,
) -> BTreeSet<IntentKey> {
    let directly_superseded: BTreeSet<_> = intents
        .iter()
        .filter_map(|((announcer, _), prior)| Some((announcer.clone(), prior.as_ref()?.clone())))
        .collect();
    intents
        .iter()
        .filter(|(key, _)| !settled.contains(*key) && !directly_superseded.contains(*key))
        .filter_map(|((announcer, _), prior)| Some((announcer.clone(), prior.as_ref()?.clone())))
        .collect()
}

fn event_env(event: &FlowEvent) -> BTreeMap<&str, &str> {
    event
        .classified_as
        .iter()
        .filter_map(|slot| slot.strip_prefix("env:")?.split_once('='))
        .collect()
}

pub(super) fn one_slot<'a>(event: &'a FlowEvent, prefix: &str) -> Option<&'a str> {
    // Only crossing provenance reserves tag and subject. Local draws and reports
    // can start directly with an env:, measure: or commit: field.
    let start = if prefix == "via:" { 2 } else { 0 };
    one_value(
        event.classified_as.iter().skip(start).map(String::as_str),
        prefix,
    )
}

fn one_value<'a>(values: impl Iterator<Item = &'a str>, prefix: &str) -> Option<&'a str> {
    let mut matching = values.filter_map(|value| value.strip_prefix(prefix));
    let value = matching.next()?;
    matching.next().is_none().then_some(value)
}

fn joined_pairs(raw: &str) -> BTreeMap<String, String> {
    raw.split(',')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use elohim_epr_rea::{AgentRef, FlowEvent, Magnitude, ReaVerb};

    use super::*;

    const CHANGE: &str = "I0123456789abcdef0123456789abcdef01234567";
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
    const GIT_REF: &str = "refs/heads/self/f4-ask";
    const SIBLING: &str = "did:key:sibling";
    const ME: &str = "did:key:me";

    fn cid(seed: &str) -> Cid {
        atom_cid(&seed.to_string()).unwrap()
    }

    fn git(root: &Path, args: &[&str]) -> String {
        let output = crate::process::build_command(
            "git",
            args,
            root,
            &[
                ("GIT_AUTHOR_NAME", "Fixture Author"),
                ("GIT_AUTHOR_EMAIL", "author@example.test"),
                ("GIT_COMMITTER_NAME", "Fixture Author"),
                ("GIT_COMMITTER_EMAIL", "author@example.test"),
            ],
        )
        .output()
        .expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("git stdout is UTF-8")
            .trim()
            .to_string()
    }

    fn event(
        measure: &str,
        kind: &str,
        resource: Cid,
        env: &[(&str, &str)],
        via: Option<&str>,
    ) -> FlowRecord {
        let mut classified_as = vec![
            format!("test:{kind}"),
            CHANGE.to_string(),
            format!("reason:{kind}"),
            format!("measure:{measure}"),
            "value:1".to_string(),
        ];
        classified_as.extend(env.iter().map(|(key, value)| format!("env:{key}={value}")));
        classified_as.extend(via.map(|writer| format!("via:{writer}")));
        FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("agent:test".to_string()),
            receiver: AgentRef("repo:test".to_string()),
            resource,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "landings".to_string(),
            },
            process: None,
            in_scope_of: cid("scope"),
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            occurred_at: "2026-11-23T00:00:00Z".to_string(),
            classified_as,
        })
    }

    fn misses(
        intent: Cid,
        miss: &str,
        p90: Option<&str>,
        wait_until: Option<&str>,
        at: &str,
        via: Option<&str>,
    ) -> FlowRecord {
        let mut env = vec![
            ("change", CHANGE),
            ("commit", COMMIT),
            ("ref", GIT_REF),
            ("miss", miss),
            ("at", at),
        ];
        if let Some(p90) = p90 {
            env.push(("p90", p90));
        }
        if let Some(wait_until) = wait_until {
            env.push(("wait_until", wait_until));
        }
        event(LANDING_MEASURE, "misses", intent, &env, via)
    }

    fn verdict(project: &str, closure: &str, success: &str, via: Option<&str>) -> FlowRecord {
        event(
            GATE_VERDICT_MEASURE,
            "verdict",
            cid("verdict-resource"),
            &[
                ("project", project),
                ("closure", closure),
                ("success", success),
            ],
            via,
        )
    }

    #[test]
    fn provenance_ignores_positional_subjects() {
        let FlowRecord::Event(mut record) = verdict("gate", "key", "true", None) else {
            unreachable!()
        };
        record.classified_as[1] = "via:subject".into();
        assert!(!crate::flow::station_crossing::is_folded(&record));
        record.classified_as.push(format!("via:{SIBLING}"));
        assert_eq!(one_slot(&record, "via:"), Some(SIBLING));
        assert_eq!(crate::flow::station_crossing::via(&record), Some(SIBLING));
    }

    fn admitted(_: &str) -> bool {
        true
    }

    fn open_miss(wait_until: Option<u64>) -> OpenMiss {
        OpenMiss {
            intent: "intent".to_string(),
            event: "event".to_string(),
            announcer: None,
            change: CHANGE.to_string(),
            commit: COMMIT.to_string(),
            git_ref: GIT_REF.to_string(),
            project: "eprfs".to_string(),
            closure: "abcdef".to_string(),
            p90_s: None,
            wait_until,
            at: None,
        }
    }

    #[test]
    fn offer_filter_settles_a_landed_miss_by_landing() {
        let (offered, settled) = offerable_misses(vec![open_miss(None)], &|_| Landing::Landed, 10);

        assert!(offered.is_empty());
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].by, SettledBy::Landing);
    }

    #[test]
    fn offer_filter_settles_a_past_wait_until() {
        let (offered, settled) =
            offerable_misses(vec![open_miss(Some(10))], &|_| Landing::NotLanded, 10);

        assert!(offered.is_empty());
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].by, SettledBy::WaitUntil);
    }

    #[test]
    fn offer_filter_prefers_landing_when_wait_until_also_passed() {
        let (offered, settled) =
            offerable_misses(vec![open_miss(Some(10))], &|_| Landing::Landed, 10);

        assert!(offered.is_empty());
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].by, SettledBy::Landing);
    }

    #[test]
    fn offer_filter_keeps_unknown_landing_with_future_wait_offerable() {
        let miss = open_miss(Some(11));
        let (offered, settled) = offerable_misses(vec![miss.clone()], &|_| Landing::Unknown, 10);

        assert_eq!(offered, vec![miss]);
        assert!(settled.is_empty());
    }

    #[test]
    fn offer_filter_keeps_not_landed_miss_without_wait_offerable() {
        let miss = open_miss(None);
        let (offered, settled) = offerable_misses(vec![miss.clone()], &|_| Landing::NotLanded, 10);

        assert_eq!(offered, vec![miss]);
        assert!(settled.is_empty());
    }

    #[test]
    fn durable_request_replays_after_session_exit_and_retains_its_report_and_verdict() {
        use elohim_epr_rea::{Commitment, CommitmentState, ResourceSpec};
        let (intent, _) = crate::flow::stations::intent_for("delivery", "verify").unwrap();
        let claim = cid("claim");
        let mut report = event("report", "done", cid("evidence"), &[], None);
        if let FlowRecord::Event(e) = &mut report {
            e.classified_as = vec![
                "report:DONE".into(),
                "delivery/verify".into(),
                format!("commit:{COMMIT}"),
            ];
            e.action = ReaVerb::Produce;
            e.fulfills.push(claim);
        }
        let posting = misses(
            cid("landing"),
            "eprfs=abcdef",
            None,
            Some("200"),
            "100",
            None,
        );
        let mut records = vec![
            (
                claim,
                FlowRecord::Commitment(Commitment {
                    action: ReaVerb::Produce,
                    provider: AgentRef("agent:prior".into()),
                    receiver: AgentRef("repo:test".into()),
                    resource_spec: ResourceSpec {
                        classified_as: vec!["gap:claimed".into(), "delivery/verify".into()],
                        quantity: None,
                    },
                    in_scope_of: intent,
                    valid_from: None,
                    valid_until: None,
                    state: CommitmentState::Active,
                    satisfies: vec![intent],
                    bound: None,
                }),
            ),
            (cid("report"), report),
            (cid("posting"), posting.clone()),
            (cid("posting"), posting),
        ];
        let read = |records: &[(Cid, FlowRecord)], now| {
            requests_with(
                records,
                &admitted,
                Some(ME),
                &|_| Landing::Unknown,
                now,
                Reports::default,
            )
        };
        let rows = read(&records, 150);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].pending);
        assert_eq!(rows[0].stations[0].commitment, claim.to_string());
        assert_eq!(rows[0].stations[0].fulfillment, cid("report").to_string());
        assert!(!read(&records, 200)[0].pending);
        let mut sibling = records.clone();
        for (_, row) in &mut sibling[2..] {
            if let FlowRecord::Event(event) = row {
                event.classified_as.push(format!("via:{SIBLING}"));
            }
        }
        let remote = read(&sibling, 150);
        assert!(remote[0].stations.is_empty());
        assert!(requests_with(
            &sibling,
            &|_| false,
            Some(ME),
            &|_| Landing::Unknown,
            150,
            Reports::default
        )
        .is_empty());
        records.push((cid("wrong"), verdict("eprfs", "other", "true", None)));
        assert!(read(&records, 150)[0].pending);
        records.push((cid("red"), verdict("eprfs", "abcdef", "false", None)));
        let history = read(&records, 150);
        assert!(!history[0].pending);
        assert_eq!(history[0].verdicts, vec![cid("red").to_string()]);
        assert_eq!(history[0].stations, rows[0].stations);
    }

    #[test]
    fn replayed_misses_event_yields_one_row() {
        let intent = cid("replay-intent");
        let event = misses(
            intent,
            "eprfs=abcdef",
            Some("eprfs=42"),
            Some("1792769289"),
            "1792769200.123",
            None,
        );
        let event_cid = cid("replay-event");
        let records = vec![(event_cid, event.clone()), (event_cid, event)];

        let rows = open_misses(&records, &admitted, None);

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].intent, intent.to_string());
        assert_eq!(rows[0].event, event_cid.to_string());
        assert_eq!(rows[0].announcer, None);
        assert_eq!(rows[0].change, CHANGE);
        assert_eq!(rows[0].commit, COMMIT);
        assert_eq!(rows[0].git_ref, GIT_REF);
        assert_eq!(rows[0].project, "eprfs");
        assert_eq!(rows[0].closure, "abcdef");
        assert_eq!(rows[0].p90_s, Some(42));
        assert_eq!(rows[0].wait_until, Some(1_792_769_289));
        assert_eq!(rows[0].at.as_deref(), Some("1792769200.123"));
    }

    #[test]
    fn re_raised_miss_keeps_first_event_and_latest_optional_values() {
        let intent = cid("reraised-intent");
        let first_cid = cid("reraised-first");
        let records = vec![
            (
                first_cid,
                misses(
                    intent,
                    "eprfs=abcdef",
                    Some("eprfs=10"),
                    Some("100"),
                    "1.000",
                    Some(SIBLING),
                ),
            ),
            (
                cid("reraised-second"),
                misses(
                    intent,
                    "eprfs=abcdef",
                    Some("eprfs=20"),
                    Some("200"),
                    "2.000",
                    Some(SIBLING),
                ),
            ),
            (
                cid("reraised-third"),
                misses(intent, "eprfs=abcdef", None, None, "3.000", Some(SIBLING)),
            ),
        ];

        let rows = open_misses(&records, &admitted, Some(ME));

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].event, first_cid.to_string());
        assert_eq!(rows[0].at.as_deref(), Some("1.000"));
        assert_eq!(rows[0].p90_s, Some(20));
        assert_eq!(rows[0].wait_until, Some(200));
    }

    #[test]
    fn green_verdict_settles_a_miss() {
        assert!(rows_with_verdict("true", "abcdef").is_empty());
    }

    #[test]
    fn red_verdict_settles_a_miss() {
        assert!(rows_with_verdict("false", "abcdef").is_empty());
    }

    #[test]
    fn verdict_for_another_closure_does_not_settle() {
        assert_eq!(rows_with_verdict("true", "fedcba").len(), 1);
    }

    #[test]
    fn miss_settled_is_the_open_misses_rule() {
        let intent = cid("settled-intent");
        let posted = (
            cid("settled-miss"),
            misses(intent, "eprfs=abcdef", None, None, "1", None),
        );
        let open = [posted.clone()];
        let intent = intent.to_string();
        assert!(!miss_settled(
            &open,
            &admitted,
            Some(ME),
            &intent,
            "eprfs",
            "abcdef"
        ));
        let answered = [
            posted,
            (
                cid("settled-verdict"),
                verdict("eprfs", "abcdef", "true", Some(SIBLING)),
            ),
        ];
        assert!(miss_settled(
            &answered,
            &admitted,
            Some(ME),
            &intent,
            "eprfs",
            "abcdef"
        ));
        assert!(miss_settled(
            &open,
            &admitted,
            Some(ME),
            &intent,
            "eprfs",
            "fedcba"
        ));
    }

    const MEASURE: &str = "measure-build-forecast";

    /// One ask for the measurement: its own intent and change, at `commit`.
    fn ask(name: &str, commit: &str) -> (Cid, FlowRecord) {
        let env = [
            ("change", name),
            ("commit", commit),
            ("ref", GIT_REF),
            ("miss", "measure-build-forecast=abcdef"),
        ];
        let intent = cid(&format!("intent {name}"));
        (
            cid(name),
            event(LANDING_MEASURE, "misses", intent, &env, None),
        )
    }

    /// `device`'s claim on the ask `name`, whose commitment is named after both.
    fn claim_on(name: &str, device: &str) -> (Cid, FlowRecord) {
        let (miss, carry) = (cid(name).to_string(), carry_on(name, device));
        let env = [
            ("project", MEASURE),
            ("closure", "abcdef"),
            ("miss", &miss),
            ("commitment", &carry),
        ];
        let intent = cid(&format!("intent {name}"));
        (
            cid(&format!("claim {name} {device}")),
            event(LANDING_MEASURE, "carry", intent, &env, Some(device)),
        )
    }

    fn carry_on(name: &str, device: &str) -> String {
        cid(&format!("carry {name} {device}")).to_string()
    }

    /// A verdict from `device` for `project`, naming the claim `carry` when there is one.
    fn result(
        project: &str,
        success: &str,
        carry: Option<&str>,
        device: &str,
    ) -> (Cid, FlowRecord) {
        let mut env = vec![
            ("project", project),
            ("closure", "abcdef"),
            ("success", success),
        ];
        env.extend(carry.map(|carry| ("carry", carry)));
        let subject = cid("verdict-resource");
        (
            cid(&format!("result {project} {success} {carry:?} {device}")),
            event(GATE_VERDICT_MEASURE, "verdict", subject, &env, Some(device)),
        )
    }

    fn open_events(records: &[(Cid, FlowRecord)]) -> BTreeSet<String> {
        open_misses(records, &admitted, Some(ME))
            .into_iter()
            .map(|miss| miss.event)
            .collect()
    }

    #[test]
    fn a_measure_is_closed_by_a_claim_that_names_the_folded_id_of_the_ask() {
        let (own, record) = ask("first", COMMIT);
        let FlowRecord::Event(asked) = &record else {
            unreachable!("ask() builds an event");
        };
        let folded = folded_id(asked, ME).expect("this device's own event");
        assert_ne!(folded, own.to_string());
        let (claim, FlowRecord::Event(mut carried)) = claim_on("first", SIBLING) else {
            unreachable!("claim_on() builds an event");
        };
        for slot in &mut carried.classified_as {
            if slot.starts_with("env:miss=") {
                *slot = format!("env:miss={folded}");
            }
        }
        let carry = carry_on("first", SIBLING);
        let mut records = vec![(own, record), (claim, FlowRecord::Event(carried))];
        assert_eq!(open_events(&records), BTreeSet::from([own.to_string()]));
        records.push(result(MEASURE, "true", Some(&carry), SIBLING));
        assert!(open_events(&records).is_empty());
    }

    #[test]
    fn a_measure_is_closed_only_by_the_result_of_a_claim_on_that_ask() {
        const OTHER: &str = "did:key:other";
        let other_commit = "f".repeat(40);
        let carry = carry_on("first", SIBLING);
        for success in ["true", "false"] {
            let mut records = vec![
                ask("first", COMMIT),
                claim_on("first", SIBLING),
                result(MEASURE, success, Some(&carry), SIBLING),
                ask("again", COMMIT),
                ask("elsewhere", &other_commit),
            ];
            let still_open =
                BTreeSet::from([cid("again"), cid("elsewhere")].map(|c| c.to_string()));
            assert_eq!(open_events(&records), still_open, "{success}");
            records.reverse();
            assert_eq!(open_events(&records), still_open, "{success}, reversed");
        }
        // A result with no claim, an unknown claim or another device's claim answers no ask.
        for (named, device) in [
            (None, SIBLING),
            (Some("bafyunknown"), SIBLING),
            (Some(carry.as_str()), OTHER),
        ] {
            let records = [
                ask("first", COMMIT),
                claim_on("first", SIBLING),
                result(MEASURE, "false", named, device),
            ];
            assert_eq!(open_events(&records).len(), 1, "{named:?} from {device}");
        }
    }

    #[test]
    fn a_measures_ask_stays_unsettled_beside_an_old_result_and_ends_with_its_own() {
        let old = carry_on("first", SIBLING);
        let mut records = vec![
            ask("first", COMMIT),
            claim_on("first", SIBLING),
            result(MEASURE, "true", Some(&old), SIBLING),
            ask("again", COMMIT),
            claim_on("again", SIBLING),
        ];
        let settled = |records: &[(Cid, FlowRecord)]| {
            let intent = cid("intent again").to_string();
            miss_settled(records, &admitted, Some(ME), &intent, MEASURE, "abcdef")
        };
        assert!(!settled(&records));
        let own = carry_on("again", SIBLING);
        records.push(result(MEASURE, "true", Some(&own), SIBLING));
        assert!(settled(&records));
    }

    #[test]
    fn a_gate_miss_still_closes_on_an_older_verdict_that_names_no_claim() {
        let records = [
            result("eprfs", "false", None, SIBLING),
            (
                cid("gate-miss"),
                misses(cid("gate-intent"), "eprfs=abcdef", None, None, "1", None),
            ),
        ];
        assert!(open_events(&records).is_empty());
    }

    fn rows_with_verdict(success: &str, closure: &str) -> Vec<OpenMiss> {
        let intent = cid("verdict-intent");
        open_misses(
            &[
                (
                    cid("verdict-miss"),
                    misses(intent, "eprfs=abcdef", None, None, "1", None),
                ),
                (
                    cid("verdict"),
                    verdict("eprfs", closure, success, Some(SIBLING)),
                ),
            ],
            &admitted,
            Some(ME),
        )
    }

    #[test]
    fn landed_withdraw_and_dismiss_settle_only_the_same_announcer() {
        for kind in ["landed", "withdraw", "dismiss"] {
            let intent = cid(&format!("settled-{kind}"));
            let miss = misses(intent, "eprfs=abcdef", None, None, "1", Some(SIBLING));
            let settlement = event(LANDING_MEASURE, kind, intent, &[], Some(SIBLING));
            assert!(open_misses(
                &[(cid("settled-miss"), miss.clone()), (cid(kind), settlement)],
                &admitted,
                Some(ME),
            )
            .is_empty());

            let other = event(LANDING_MEASURE, kind, intent, &[], Some("did:key:other"));
            assert_eq!(
                open_misses(
                    &[
                        (cid("unsettled-miss"), miss),
                        (cid("other-settlement"), other)
                    ],
                    &admitted,
                    Some(ME),
                )
                .len(),
                1
            );
        }
    }

    #[test]
    fn live_successor_from_the_same_announcer_settles_a_miss() {
        let intent = cid("superseded-intent");
        let successor = cid("successor-intent");
        let successor_event = event(
            LANDING_MEASURE,
            "intent",
            successor,
            &[("supersedes", &intent.to_string())],
            Some(SIBLING),
        );
        let records = vec![
            (
                cid("superseded-miss"),
                misses(intent, "eprfs=abcdef", None, None, "1", Some(SIBLING)),
            ),
            (cid("successor-event"), successor_event),
        ];

        assert!(open_misses(&records, &admitted, Some(ME)).is_empty());
    }

    #[test]
    fn landed_for_the_same_change_settles_a_different_intent() {
        let intent = cid("change-landed-intent");
        let landed_intent = cid("change-landed-successor");
        let records = vec![
            (
                cid("change-landed-miss"),
                misses(intent, "eprfs=abcdef", None, None, "1", Some(SIBLING)),
            ),
            (
                cid("change-landed-event"),
                event(
                    LANDING_MEASURE,
                    "landed",
                    landed_intent,
                    &[("change", CHANGE)],
                    Some(SIBLING),
                ),
            ),
        ];

        assert!(open_misses(&records, &admitted, Some(ME)).is_empty());
    }

    #[test]
    fn later_misses_for_the_same_change_settle_the_prior_intent() {
        let prior = cid("changed-prior-intent");
        let later = cid("changed-later-intent");
        let records = vec![
            (
                cid("changed-prior-event"),
                misses(prior, "eprfs=abcdef", None, None, "1", Some(SIBLING)),
            ),
            (
                cid("changed-later-event"),
                misses(later, "eprfs=fedcba", None, None, "2", Some(SIBLING)),
            ),
        ];

        let rows = open_misses(&records, &admitted, Some(ME));

        assert!(rows.iter().all(|row| row.intent != prior.to_string()));
    }

    #[test]
    fn earlier_misses_for_the_same_change_do_not_settle_the_later_intent() {
        let prior = cid("ordered-prior-intent");
        let later = cid("ordered-later-intent");
        let later_event = cid("ordered-later-event");
        let records = vec![
            (
                cid("ordered-prior-event"),
                misses(prior, "eprfs=abcdef", None, None, "1", Some(SIBLING)),
            ),
            (
                later_event,
                misses(later, "eprfs=fedcba", None, None, "2", Some(SIBLING)),
            ),
        ];

        let rows = open_misses(&records, &admitted, Some(ME));

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].intent, later.to_string());
        assert_eq!(rows[0].event, later_event.to_string());
    }

    #[test]
    fn wait_until_in_the_past_does_not_settle() {
        let intent = cid("past-wait-intent");
        let records = vec![(
            cid("past-wait-event"),
            misses(intent, "eprfs=abcdef", None, Some("1"), "1", None),
        )];

        let rows = open_misses(&records, &admitted, None);

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].wait_until, Some(1));
    }

    #[test]
    fn unadmitted_via_writer_is_ignored() {
        let intent = cid("unadmitted-intent");
        let records = vec![(
            cid("unadmitted-event"),
            misses(intent, "eprfs=abcdef", None, None, "1", Some(SIBLING)),
        )];

        assert!(open_misses(&records, &|_| false, Some(ME)).is_empty());
    }

    #[test]
    fn unadmitted_verdict_does_not_settle() {
        let intent = cid("unadmitted-verdict-intent");
        let records = vec![
            (
                cid("unadmitted-verdict-miss"),
                misses(intent, "eprfs=abcdef", None, None, "1", None),
            ),
            (
                cid("unadmitted-verdict"),
                verdict("eprfs", "abcdef", "true", Some(SIBLING)),
            ),
        ];

        assert_eq!(open_misses(&records, &|_| false, Some(ME)).len(), 1);
    }

    #[test]
    fn via_equal_to_me_is_ignored() {
        let intent = cid("loopback-intent");
        let records = vec![(
            cid("loopback-event"),
            misses(intent, "eprfs=abcdef", None, None, "1", Some(ME)),
        )];

        assert!(open_misses(&records, &admitted, Some(ME)).is_empty());
    }

    #[test]
    fn git_landing_probe_distinguishes_ancestor_descendant_and_missing_ref() {
        let repo = tempfile::tempdir().expect("repo");
        git(repo.path(), &["init", "-q"]);
        std::fs::write(repo.path().join("one"), "one\n").expect("first file");
        git(repo.path(), &["add", "one"]);
        git(repo.path(), &["commit", "-q", "-m", "first"]);
        let first = git(repo.path(), &["rev-parse", "HEAD"]);

        std::fs::write(repo.path().join("two"), "two\n").expect("second file");
        git(repo.path(), &["add", "two"]);
        git(repo.path(), &["commit", "-q", "-m", "second"]);
        let second = git(repo.path(), &["rev-parse", "HEAD"]);
        let integration_ref = "refs/remotes/origin/dev";
        git(repo.path(), &["update-ref", integration_ref, &first]);

        assert_eq!(
            git_landing_status(repo.path(), &first, integration_ref),
            Landing::Landed
        );
        assert_eq!(
            git_landing_status(repo.path(), &second, integration_ref),
            Landing::NotLanded
        );
        assert_eq!(
            git_landing_status(repo.path(), &first, "refs/remotes/origin/absent"),
            Landing::Unknown
        );
    }

    #[test]
    fn a_hand_over_miss_stays_offered_until_its_commit_reaches_an_integration_ref() {
        // Integrator review, 2026-11-25: a hand-over pushes its commit to a self/ ref at once, so
        // landing on the miss's own ref settled every hand-over miss the moment it was posted.
        let repo = tempfile::tempdir().expect("repo");
        git(repo.path(), &["init", "-q"]);
        std::fs::write(repo.path().join("one"), "one\n").expect("first file");
        git(repo.path(), &["add", "one"]);
        git(repo.path(), &["commit", "-q", "-m", "first"]);
        let first = git(repo.path(), &["rev-parse", "HEAD"]);
        std::fs::write(repo.path().join("two"), "two\n").expect("second file");
        git(repo.path(), &["add", "two"]);
        git(repo.path(), &["commit", "-q", "-m", "second"]);
        let second = git(repo.path(), &["rev-parse", "HEAD"]);

        let mut miss = open_miss(None);
        miss.commit = second.clone();
        miss.git_ref = "refs/heads/self/ethosengine-lane".to_string();

        // Neither integration ref fetched: landing is unknown, so the miss stays offered.
        assert_eq!(landing_probe(repo.path())(&miss), Landing::Unknown);

        // The hand-over ref exists on origin and points at the commit; dev holds only the first.
        git(
            repo.path(),
            &[
                "update-ref",
                "refs/remotes/origin/self/ethosengine-lane",
                &second,
            ],
        );
        git(
            repo.path(),
            &["update-ref", "refs/remotes/origin/dev", &first],
        );
        let landing = landing_probe(repo.path());
        assert_eq!(landing(&miss), Landing::NotLanded);
        let (offered, settled) = offerable_misses(vec![miss.clone()], &landing, 10);
        assert_eq!(offered, vec![miss.clone()]);
        assert!(settled.is_empty());

        // Once dev reaches the commit, the miss is settled by landing.
        git(
            repo.path(),
            &["update-ref", "refs/remotes/origin/dev", &second],
        );
        assert_eq!(landing_probe(repo.path())(&miss), Landing::Landed);

        // main alone counts as an integration ref too.
        git(
            repo.path(),
            &["update-ref", "-d", "refs/remotes/origin/dev"],
        );
        git(
            repo.path(),
            &["update-ref", "refs/remotes/origin/main", &second],
        );
        assert_eq!(landing_probe(repo.path())(&miss), Landing::Landed);
        let _ = first;
    }

    /// The per-commit form the batched probe replaced, kept as the oracle: one `merge-base` per
    /// fetched integration ref, landed on either wins, any `NotLanded` beats every `Unknown`.
    fn per_commit_landing(root: &Path, commit: &str) -> Landing {
        let absent = absent_integration_refs(root);
        let mut status = Landing::Unknown;
        for reference in INTEGRATION_REFS.iter().filter(|r| !absent.contains(r)) {
            match git_landing_status(root, commit, reference) {
                Landing::Landed => return Landing::Landed,
                Landing::NotLanded => status = Landing::NotLanded,
                Landing::Unknown => {}
            }
        }
        status
    }

    fn commit_file(root: &Path, name: &str) -> String {
        std::fs::write(root.join(name), format!("{name}\n")).expect("fixture file");
        git(root, &["add", name]);
        git(root, &["commit", "-q", "-m", name]);
        git(root, &["rev-parse", "HEAD"])
    }

    fn spawns_during(probe: impl FnOnce()) -> usize {
        let before = GIT_SPAWNS.with(std::cell::Cell::get);
        probe();
        GIT_SPAWNS.with(std::cell::Cell::get) - before
    }

    struct Row179 {
        repo: tempfile::TempDir,
        dev_tip: String,
        main_tip: String,
        /// Full object IDs: every answer must equal the per-commit form's.
        full: Vec<String>,
        /// Names a miss writer never records: each is `Unknown` without reaching Git.
        refused: Vec<String>,
    }

    impl Row179 {
        /// Point exactly the named integration refs at their tips and delete the others.
        fn fetch_only(&self, refs: &[&str]) {
            for (name, tip) in [("dev", &self.dev_tip), ("main", &self.main_tip)] {
                let reference = format!("refs/remotes/origin/{name}");
                if refs.contains(&name) {
                    git(self.repo.path(), &["update-ref", &reference, tip]);
                } else {
                    let _ = crate::process::build_command(
                        "git",
                        &["update-ref", "-d", &reference],
                        self.repo.path(),
                        &[],
                    )
                    .status();
                }
            }
        }
    }

    /// Row 179 fixture: dev and main diverge, a side branch and a dangling commit land on neither,
    /// a tree, a blob and an unknown ID name no landed commit, and the refused names cover an
    /// abbreviation, a ref name, case, non-hex, whitespace, NUL, a newline and the empty name.
    fn row_179_fixture() -> Row179 {
        let repo = tempfile::tempdir().expect("repo");
        let root = repo.path();
        git(root, &["init", "-q", "-b", "trunk"]);
        let first = commit_file(root, "first");
        let second = commit_file(root, "second");
        let dev_tip = commit_file(root, "dev-tip");
        git(root, &["checkout", "-q", "-b", "mainline", &first]);
        let main_tip = commit_file(root, "main-tip");
        git(root, &["checkout", "-q", "-b", "side", &second]);
        let side = commit_file(root, "side");
        let tree = git(root, &["rev-parse", "HEAD^{tree}"]);
        let blob = git(root, &["rev-parse", "HEAD:side"]);
        let dangling = git(root, &["commit-tree", &tree, "-m", "dangling"]);
        let refused = vec![
            first[..12].to_string(),
            "HEAD".to_string(),
            "refs/remotes/origin/dev".to_string(),
            first.to_uppercase(),
            "g".repeat(40),
            format!("{first} "),
            format!(" {first}"),
            format!("{first}\0garbage"),
            format!("{}\0", &first[..39]),
            format!("{first}\n{side}"),
            String::new(),
        ];
        let full = vec![
            first,
            second,
            dev_tip.clone(),
            main_tip.clone(),
            side,
            dangling,
            tree,
            blob,
            "0".repeat(40),
            "0".repeat(64),
        ];
        Row179 {
            repo,
            dev_tip,
            main_tip,
            full,
            refused,
        }
    }

    fn probe_answers(root: &Path, names: &[String]) -> Vec<Landing> {
        let probe = landing_probe(root);
        names
            .iter()
            .map(|name| {
                let mut miss = open_miss(None);
                miss.commit = name.clone();
                probe(&miss)
            })
            .collect()
    }

    #[test]
    fn row_179_batched_probe_answers_exactly_as_the_per_commit_form_for_every_full_id() {
        let fixture = row_179_fixture();
        let root = fixture.repo.path();
        for refs in [&["dev", "main"][..], &["dev"], &["main"], &[]] {
            fixture.fetch_only(refs);
            let answers = probe_answers(root, &fixture.full);
            for (name, answer) in fixture.full.iter().zip(answers) {
                assert_eq!(
                    answer,
                    per_commit_landing(root, name),
                    "refs {refs:?}, commit {name:?}"
                );
            }
        }
        // The fixture really exercises each answer.
        fixture.fetch_only(&["main"]);
        let answers = probe_answers(root, &fixture.full);
        assert_eq!(answers[3], Landing::Landed, "main's tip with main only");
        assert_eq!(answers[2], Landing::NotLanded, "dev's tip with main only");
        assert_eq!(answers[7], Landing::Unknown, "a blob");
    }

    #[test]
    fn row_179_a_name_that_is_not_a_full_object_id_is_unknown_without_reaching_git() {
        let fixture = row_179_fixture();
        let root = fixture.repo.path();
        fixture.fetch_only(&["dev", "main"]);
        let mut answers = Vec::new();
        let spawns = spawns_during(|| answers = probe_answers(root, &fixture.refused));
        assert_eq!(answers, vec![Landing::Unknown; fixture.refused.len()]);
        // Only the two show-ref checks: neither rev-list nor the batch process is started.
        assert_eq!(spawns, 2, "{:?}", fixture.refused);
    }

    #[test]
    fn row_179_batched_probe_spawns_the_same_git_processes_for_one_miss_or_sixty() {
        let fixture = row_179_fixture();
        let root = fixture.repo.path();
        fixture.fetch_only(&["dev", "main"]);
        let mut answers = Vec::new();
        let one = spawns_during(|| answers = probe_answers(root, &fixture.full[..1]));
        assert_eq!(answers, vec![Landing::Landed]);
        let mut commits = fixture.full[..1].to_vec();
        for index in 0..59 {
            commits.push(commit_file(root, &format!("many-{index}")));
        }
        let sixty = spawns_during(|| answers = probe_answers(root, &commits));
        let mut expected = vec![Landing::Landed];
        expected.extend(vec![Landing::NotLanded; 59]);
        assert_eq!(answers, expected);
        // Two `show-ref` checks for the fetched refs, one `rev-list`, one `cat-file --batch-check`.
        assert_eq!((one, sixty), (4, 4));
        let per_commit = spawns_during(|| {
            for commit in &commits {
                per_commit_landing(root, commit);
            }
        });
        assert!(
            per_commit > 60,
            "the oracle spawns per commit: {per_commit}"
        );
    }

    #[test]
    fn row_179_a_misses_record_without_a_full_commit_id_is_not_a_miss() {
        let well_formed = cid("row-179-well-formed-intent");
        let mut records = vec![(
            cid("row-179-well-formed-event"),
            misses(well_formed, "eprfs=abcdef", None, None, "1", None),
        )];
        let malformed = [COMMIT[..12].to_string(), COMMIT.to_uppercase()];
        for (index, commit) in malformed.iter().enumerate() {
            let change = format!("I{index}row179");
            let env = vec![
                ("change", change.as_str()),
                ("commit", commit.as_str()),
                ("ref", GIT_REF),
                ("miss", "eprfs=abcdef"),
                ("at", "1"),
            ];
            records.push((
                cid(&format!("row-179-malformed-event-{index}")),
                event(
                    LANDING_MEASURE,
                    "misses",
                    cid(&format!("row-179-malformed-intent-{index}")),
                    &env,
                    None,
                ),
            ));
        }

        let rows = open_misses(&records, &admitted, None);

        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].intent, well_formed.to_string());
        assert_eq!(rows[0].commit, COMMIT);
    }
}
