//! Exercise the actual recorder/producer boundary in a disposable private store.
//! A witness is a rebuildable check, never a release, participant claim or admission.
use super::{load_policy, policy_root, Result};
use crate::flow::ledger_view::LocalFlowStore;
use crate::flow::memory::recall::{bounded_command, ProcessOutcome};
use elohim_epr_rea::{feedback::Policy, FlowRecord, FlowStore};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

const CHECK: &str = "private-feedback-loop";
// brit-cli/tests/feedback.rs pins both probes at tags brit-v0.3.13, brit-v0.3.16 and brit-v0.3.17, in capture_sends_claim_and_emitter_in_environment_without_changing_argv (`status --no-write` exits 0 and captures claim brit/command:status, operation status, outcome passed) and capture_is_structured_correlated_and_subordinate_to_the_command (`log --unknown-secret-option` exits 2 and captures operation log, outcome refused, never the option's text).
// Not `--version`: since brit f3831cc3f (0.3.17) a version or help display spawns no feedback
// recorder, so it captures nothing. Not `rev-parse HEAD`: it captures a pass only since 0.3.17,
// and it needs a born HEAD. Both pinned tests run in a repository with one commit (an unborn one
// is pinned only from brit 0.3.19), so the fixture is made one before Brit is probed.
const SUCCESS_PROBE: [&str; 2] = ["status", "--no-write"];
const REFUSAL_PROBE: [&str; 2] = ["log", "--unknown-secret-option"];
const PRIVATE_ARGUMENT: &str = REFUSAL_PROBE[1];
const OUTPUT_LIMIT: usize = 1024 * 1024;
const COMMAND_SECONDS: f64 = 10.0;

struct Failure {
    outcome: &'static str,
    summary: &'static str,
}
type Checked<T> = std::result::Result<T, Failure>;
fn failed(summary: &'static str) -> Failure {
    Failure {
        outcome: "failed",
        summary,
    }
}
fn absent(summary: &'static str) -> Failure {
    Failure {
        outcome: "skipped",
        summary,
    }
}

pub(super) fn run(options: &BTreeMap<String, String>, machine: bool) -> Result<()> {
    let recorder_only = options.contains_key("recorder-only");
    let mode = if recorder_only {
        "recorder-only"
    } else {
        "pair"
    };
    let checked = qualify(options, recorder_only);
    let (outcome, summary, observed) = match checked {
        Ok(evidence) => (
            "passed",
            if recorder_only {
                "Recorder qualified in isolation; the Brit/EPR pair remains unqualified."
            } else {
                "Selected pair retained private outcomes and proposed a native intent without admitting repair."
            },
            evidence,
        ),
        Err(error) => (error.outcome, error.summary, json!({})),
    };
    let mut observed = observed;
    observed["mode"] = json!(mode);
    observed["fixtureOnly"] = json!(true);
    observed["pairQualified"] = json!(outcome == "passed" && !recorder_only);
    let witness = json!({"checkId":CHECK,"outcome":outcome,"summary":summary,"observed":observed});
    if machine {
        println!("{}", serde_json::to_string(&witness)?);
    } else {
        println!("{CHECK}: {outcome} — {summary}");
    }
    if outcome != "passed" {
        return Err("feedback qualification did not pass".into());
    }
    Ok(())
}

/// Qualification is a functional check, not a security check. It shows that this recorder and
/// the selected Brit, run together on the pinned probes, retain the outcomes the contract names.
/// It cannot show that the Brit is honest: the candidate runs with EPR_FEEDBACK_ROOT naming the
/// fixture's store, so a hostile Brit can write the expected rows itself and forge a passing
/// pair. Within a landing, trust in a Brit's bytes rests on their release attestation and on the
/// witnessed success, both checked before the feedback health that runs qualification
/// (bin_store/landing.rs); a passing qualification adds no trust to bytes those have not
/// admitted. A hand-run `epr feedback qualify` checks nothing first: it runs whatever Brit it is
/// given, and its pass says only that the pair works.
fn qualify(options: &BTreeMap<String, String>, recorder_only: bool) -> Checked<Value> {
    if recorder_only == options.contains_key("brit") {
        return Err(failed(
            "Choose exactly one of --brit PATH or --recorder-only.",
        ));
    }
    if options
        .keys()
        .any(|key| !["root", "brit", "recorder-only"].contains(&key.as_str()))
    {
        return Err(failed("Unsupported qualification option."));
    }
    let root = policy_root(options.get("root").map(String::as_str))
        .map_err(|_| absent("Contextual feedback policy is unavailable; capture is unmeasured."))?;
    if !root.join(".epr-meta/feedback-policy.json").is_file() {
        return Err(absent(
            "Contextual feedback policy is unavailable; capture is unmeasured.",
        ));
    }
    let policy = load_policy(&root)
        .map_err(|_| failed("Contextual feedback policy or capacity binding is invalid."))?;
    if !policy.automatic_capture {
        return Err(failed(
            "Contextual policy does not authorize automatic feedback capture.",
        ));
    }
    if !policy.producers.iter().any(|producer| producer == "brit") {
        return Err(failed(
            "Contextual policy does not enable Brit's feedback producer.",
        ));
    }
    if !policy.deliberate_evidence || policy.response == elohim_epr_rea::feedback::Response::Report
    {
        return Err(failed(
            "Contextual policy does not authorize feedback proposals.",
        ));
    }
    if policy.capacity.is_none() {
        return Err(absent(
            "Version-pinned feedback capacity policy is required for qualification.",
        ));
    }
    let recorder =
        std::env::current_exe().map_err(|_| absent("Recorder executable is unavailable."))?;
    let brit = options
        .get("brit")
        .map(|path| executable(Path::new(path)))
        .transpose()?;
    let fixture = tempfile::Builder::new()
        .prefix("brit-feedback-qualify-")
        .tempdir()
        .map_err(|_| absent("Private qualification fixture could not be created."))?;
    prepare(fixture.path(), &policy, &recorder)?;
    if brit.is_some() {
        commit_fixture(fixture.path())?;
    }
    let probe = Probe {
        root: fixture.path(),
        recorder: &recorder,
        run: run_token(fixture.path()),
    };
    probe.feedback(&["migrate", "--legacy-writers-quiesced"])?;
    for (id, outcome, args, expected) in [
        ("success", "passed", SUCCESS_PROBE, 0),
        ("refusal", "refused", REFUSAL_PROBE, 2),
    ] {
        let invocation = probe.invocation(id);
        if let Some(brit) = &brit {
            probe.brit(brit, id, &args, expected, fixture.path())?;
        } else {
            // The simulated producer names the operation the probe's own argv names.
            probe.feedback(&[
                "capture",
                "--producer",
                "brit",
                "--operation",
                args[0],
                "--outcome",
                outcome,
                "--invocation",
                &invocation,
            ])?;
        }
    }
    let list = probe.feedback(&["list"])?;
    let (occurrences, refusal) = check_outcomes(&list, &probe, brit.is_some())?;
    if probe.feedback(&["list"])? != list {
        return Err(failed("Reopening changed retained experiences."));
    }
    check_private_bytes(fixture.path())?;
    let proposal = probe.feedback(&[
        "propose",
        "--id",
        &refusal,
        "--as",
        "agent:probe@fixture",
        "--objective",
        "Restore the refused fixture operation.",
    ])?;
    let intent = proposal["intent"]
        .as_str()
        .ok_or_else(|| failed("Proposal did not identify a native intent."))?;
    if proposal["admitted"] != false {
        return Err(failed("Proposal improperly admitted repair."));
    }
    check_proposal(fixture.path(), intent, &refusal)?;
    let triage = probe.feedback(&["triage", "--response", "repair"])?;
    check_triage(&triage, &occurrences)?;
    if let Some(brit) = &brit {
        let before = probe.feedback(&["list"])?;
        for (id, args, expected) in [
            ("recorder-success", SUCCESS_PROBE, 0),
            ("recorder-refusal", REFUSAL_PROBE, 2),
        ] {
            let output =
                probe.brit(brit, id, &args, expected, &fixture.path().join("no-policy"))?;
            if !String::from_utf8_lossy(&output.stderr).contains("feedback capture gap") {
                return Err(failed("Recorder failure was not visible."));
            }
        }
        if before != probe.feedback(&["list"])? {
            return Err(failed("Recorder failure altered retained evidence."));
        }
    }
    Ok(
        json!({"occurrences":occurrences,"proposal":intent,"admitted":false,
        "recorderFailurePreservesExit":brit.is_some(),"recorder":recorder,"brit":brit,
        "policy":policy.id,"capacity":policy.capacity}),
    )
}

fn executable(path: &Path) -> Checked<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = path
        .canonicalize()
        .map_err(|_| absent("Brit executable is unavailable; capture is unmeasured."))?;
    let metadata = path
        .metadata()
        .map_err(|_| absent("Brit executable is unavailable; capture is unmeasured."))?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
        return Err(absent(
            "Brit executable is unavailable; capture is unmeasured.",
        ));
    }
    if path.file_name().is_some_and(|name| name == "bin-launch") {
        return Err(absent("Resolve Brit to its immutable executable before qualification; a launcher can change session pins."));
    }
    Ok(path)
}

fn prepare(root: &Path, policy: &Policy, recorder: &Path) -> Checked<()> {
    let operation = || -> Result<()> {
        std::fs::create_dir(root.join(".epr-meta"))?;
        std::fs::create_dir(root.join("bin"))?;
        // The resolved snapshot carries the policy CID; no registry or live store is copied.
        std::fs::write(
            root.join(".epr-meta/feedback-policy.json"),
            serde_json::to_vec(policy)?,
        )?;
        std::os::unix::fs::symlink(recorder, root.join("bin/epr"))?;
        Ok(())
    };
    operation().map_err(|_| absent("Private qualification fixture could not be prepared."))
}

/// A token of this run's own: each qualification is its own reporting session, so a success
/// marker a Brit kept from an earlier qualification can never stand in for this run's capture
/// (Brit records a success once per claim, outcome and session).
fn run_token(fixture: &Path) -> String {
    let name = fixture.file_name().map(|name| name.to_string_lossy());
    let token: String = name
        .as_deref()
        .unwrap_or_default()
        .trim_start_matches("brit-feedback-qualify-")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    format!("{token}{}{nanos}", std::process::id())
}

/// The pinned probes run in a repository with one commit. Git builds it offline, with a fixed
/// identity and date and no system, global or template configuration, so no user setup is read.
fn commit_fixture(root: &Path) -> Checked<()> {
    for args in [
        &["init", "--quiet", "--template=", "--initial-branch=main"][..],
        &[
            "-c",
            "commit.gpgSign=false",
            "commit",
            "--quiet",
            "--allow-empty",
            "--no-verify",
            "-m",
            "qualification fixture",
        ][..],
    ] {
        // Two causes, two cures: a git that cannot be started (install it, or put it on PATH),
        // and a git that ran and exited non-zero (read why init or the commit failed).
        let Ok(status) = crate::git::native_command(root)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env_remove("GIT_CONFIG_COUNT")
            .env_remove("GIT_CONFIG_PARAMETERS")
            .env("GIT_AUTHOR_NAME", "epr qualification")
            .env("GIT_AUTHOR_EMAIL", "qualification@fixture.invalid")
            .env("GIT_AUTHOR_DATE", "2000-01-01T00:00:00Z")
            .env("GIT_COMMITTER_NAME", "epr qualification")
            .env("GIT_COMMITTER_EMAIL", "qualification@fixture.invalid")
            .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
        else {
            return Err(absent("Git could not be run; coverage is unmeasured."));
        };
        if !status.success() {
            return Err(absent(
                "Git could not commit the private qualification repository; coverage is unmeasured.",
            ));
        }
    }
    Ok(())
}

struct Probe<'a> {
    root: &'a Path,
    recorder: &'a Path,
    run: String,
}
impl Probe<'_> {
    /// The declared invocation of one probe, unique to this run.
    fn invocation(&self, id: &str) -> String {
        format!("{id}-{}", self.run)
    }
    /// The runs a retained capture of probe `id` may carry: the declared invocation (an
    /// operation capture), or the reporting unit a claim capture derives from it and the
    /// inherited session, exactly as Brit and the recorder compute it.
    fn runs(&self, id: &str) -> [String; 2] {
        self.runs_with(id, &|name| std::env::var(name).ok())
    }
    /// `runs` over a given environment. The invocation is always set, so the claimed key is
    /// `invocation-…` whatever the clock: never the `day-…` key of a capture with neither a
    /// session nor an invocation, which would change at midnight and match another run's.
    fn runs_with(&self, id: &str, env: &dyn Fn(&str) -> Option<String>) -> [String; 2] {
        let invocation = self.invocation(id);
        let claimed = super::claim::session_key(
            &|name| {
                if name == super::claim::INVOCATION_VAR {
                    Some(invocation.clone())
                } else {
                    env(name)
                }
            },
            0,
        );
        [invocation, claimed]
    }
    fn command(&self, binary: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(binary);
        command.args(args).current_dir(self.root);
        for key in [
            "EPR_BIN",
            "BRIT_BIN",
            "EPR_PIN_CID",
            "BRIT_PIN_CID",
            "EPR_REPO_ROOT",
        ]
        .into_iter()
        .chain(crate::process::GIT_LOCATION_ENV)
        {
            command.env_remove(key);
        }
        // Only the fixed fixture directory can supply the recorder; no inherited candidate wins.
        let paths = std::iter::once(self.root.join("bin"))
            .chain(std::env::split_paths(
                &std::env::var_os("PATH").unwrap_or_default(),
            ))
            .collect::<Vec<_>>();
        if let Ok(path) = std::env::join_paths(paths) {
            command.env("PATH", path);
        }
        // No probe may touch the device's real session store or key. The recorder never needed a
        // lazy session open: `epr feedback` is dispatched before session discovery (main.rs). An
        // inherited EPR_SESSION_LAZY (bin-launch sets it for `epr feedback`) would instead make
        // any other epr verb a candidate Brit runs open an envelope in the device's store, so it
        // is removed. And the only device home a probe can resolve is the fixture's own, empty
        // one, so even a child that asks for a lazy open itself reaches no record, lock or key
        // outside this run. The claim key reads only session variables, which stay inherited.
        command
            .env_remove("EPR_SESSION_LAZY")
            .env_remove(crate::device_key::DEVICE_KEY_ENV)
            .env("XDG_CONFIG_HOME", self.root.join(".device-config"))
            .env("EPR_FEEDBACK_ROOT", self.root);
        // Nor berth's. Brit never runs berth, but a candidate can find it on PATH, and berth
        // keeps its store at $BERTH_DIR, else $CLAUDE_CONFIG_DIR/berth, else the device's state
        // directory (genesis/agentic/bin/berth store_dir and resolve_locations). Every inherited
        // BERTH_* goes, with the shift variables that hand berth's leases to the host guardian and
        // epr's own berth override, and BERTH_DIR names an empty store inside the fixture.
        for (key, _) in std::env::vars_os() {
            if key.to_str().is_some_and(|key| key.starts_with("BERTH_")) {
                command.env_remove(key);
            }
        }
        command
            .env_remove("EPR_BERTH_BIN")
            .env_remove("ELOHIM_SHIFT_BERTH_ADDRESS")
            .env_remove("ELOHIM_SHIFT_BERTH_TOKEN")
            .env("BERTH_DIR", self.root.join(".berth"));
        command
    }
    fn invoke(&self, command: Command) -> Checked<ProcessOutcome> {
        let output =
            bounded_command(command, OUTPUT_LIMIT, COMMAND_SECONDS, None).map_err(|_| {
                absent("Selected executable could not be started; coverage is unmeasured.")
            })?;
        if output.error.is_some() {
            return Err(absent(
                "Selected executable exceeded the qualification boundary; coverage is unmeasured.",
            ));
        }
        Ok(output)
    }
    fn feedback(&self, args: &[&str]) -> Checked<Value> {
        let mut command = self.command(self.recorder, &["feedback"]);
        command
            .args(args)
            .arg("--root")
            .arg(self.root)
            .arg("--json");
        let output = self.invoke(command)?;
        if output.status != Some(0) {
            return Err(failed(
                "Recorder refused the required native feedback interface.",
            ));
        }
        serde_json::from_slice(&output.stdout)
            .map_err(|_| failed("Recorder returned an invalid native response."))
    }
    fn brit(
        &self,
        brit: &Path,
        id: &str,
        args: &[&str],
        expected: i32,
        capture_root: &Path,
    ) -> Checked<ProcessOutcome> {
        let mut command = self.command(brit, args);
        // Brit prints its capture-gap notice once per session, claimed by a file under
        // $XDG_CACHE_HOME/brit/feedback-notices keyed by the inherited session id (or the UTC
        // day). The probe's own session may already have claimed it, so each invocation gets a
        // cache of its own and no inherited BRIT_QUIET: the notice this probe asserts is then
        // printed by every invocation, under a Brit that claims once and one that does not.
        // Brit's gap spool lives under $XDG_STATE_HOME: it stays in the fixture too, so a
        // qualification neither reads nor leaves a spool entry outside its own run.
        command
            .env_remove("BRIT_QUIET")
            .env(
                "XDG_CACHE_HOME",
                self.root.join(".brit-notice-cache").join(id),
            )
            .env("XDG_STATE_HOME", self.root.join(".brit-state"))
            .env(super::claim::INVOCATION_VAR, self.invocation(id))
            .env("EPR_FEEDBACK_ROOT", capture_root);
        let output = self.invoke(command)?;
        if output.status != Some(expected) {
            return Err(failed("Brit did not preserve the expected command exit."));
        }
        Ok(output)
    }
}

/// The operation a retained occurrence names: the `brit/command:<operation>` claim of a claim
/// capture, or the `brit:<operation>` subject of an operation capture. A claim capture stores no
/// operation field of its own; its claim is where the operation is kept.
fn operation(occurrence: &Value) -> Option<&str> {
    let subject = occurrence["subject"].as_str()?;
    subject
        .strip_prefix("brit/command:")
        .or_else(|| subject.strip_prefix("brit:"))
}

/// Each probe's row is the one this run's own invocation correlates (another run's capture of
/// the same operation and outcome is not counted), with the probe's outcome and its operation.
/// In a pair the success is the claim the pinned probe captures, `brit/command:status`; the
/// simulated producer of a recorder-only check captures operations, not claims.
fn check_outcomes(list: &Value, probe: &Probe, pair: bool) -> Checked<(Vec<String>, String)> {
    let rows = list["experiences"]
        .as_array()
        .filter(|rows| rows.len() == 2)
        .ok_or_else(|| failed("The pair did not retain both command outcomes."))?;
    let mut ids = Vec::new();
    for (id, outcome, args) in [
        ("success", "passed", SUCCESS_PROBE),
        ("refusal", "refused", REFUSAL_PROBE),
    ] {
        let runs = probe.runs(id);
        let row = rows
            .iter()
            .find(|row| {
                runs.iter()
                    .any(|run| row["occurrence"]["source"]["run"] == *run)
            })
            .ok_or_else(|| failed("Retained invocation correlation does not match."))?;
        let occurrence = &row["occurrence"];
        let claimed = !pair
            || id != "success"
            || occurrence["subject"] == format!("brit/command:{}", args[0]);
        if occurrence["outcome"] != outcome
            || operation(occurrence) != Some(args[0])
            || !claimed
            || occurrence["count"] != 1
            || occurrence["source"]["producer"] != "brit"
        {
            return Err(failed("Retained command outcome does not match."));
        }
        if row["experiencedRecovery"] != false || row["commitments"] != json!([]) {
            return Err(failed(
                "Probe capture created a commitment or claimed recovery.",
            ));
        }
        ids.push(
            row["cid"]
                .as_str()
                .ok_or_else(|| failed("Retained occurrence has no address."))?
                .to_owned(),
        );
    }
    Ok((ids.clone(), ids[1].clone()))
}

fn check_private_bytes(root: &Path) -> Checked<()> {
    let dir = crate::flow::plane::feedback_dir(root)
        .map_err(|_| failed("Retained evidence is unavailable."))?;
    let files = std::fs::read_dir(dir).map_err(|_| failed("Retained evidence is unavailable."))?;
    for entry in files {
        let path = entry
            .map_err(|_| failed("Retained evidence is unreadable."))?
            .path();
        if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            let bytes = std::fs::read_to_string(path)
                .map_err(|_| failed("Retained evidence is unreadable."))?;
            if bytes.contains(PRIVATE_ARGUMENT) {
                return Err(failed(
                    "Automatic capture retained the private command argument.",
                ));
            }
        }
    }
    Ok(())
}

fn check_proposal(root: &Path, intent: &str, occurrence: &str) -> Checked<()> {
    let records = LocalFlowStore::open(root)
        .and_then(|store| store.records())
        .map_err(|_| failed("Native proposal evidence is unreadable."))?;
    let valid = match records.as_slice() {
        [(id, FlowRecord::Intent(record))] => {
            id.to_string() == intent && record.in_scope_of.to_string() == occurrence
        }
        _ => false,
    };
    if !valid {
        return Err(failed(
            "Native proposal did not produce exactly one intent scoped to the refused occurrence.",
        ));
    }
    Ok(())
}

fn check_triage(triage: &Value, occurrences: &[String]) -> Checked<()> {
    let rows = triage["rows"]
        .as_array()
        .filter(|rows| rows.len() == occurrences.len())
        .ok_or_else(|| failed("Triage did not retain the measured occurrences."))?;
    if !occurrences
        .iter()
        .all(|id| rows.iter().any(|row| row["experience"]["cid"] == *id))
        || !rows.iter().all(|row| {
            row["admitted"] == false
                && row["waiting"].as_array().is_some_and(|reasons| {
                    reasons.iter().any(|reason| {
                        reason
                            .as_str()
                            .is_some_and(|reason| reason.contains("commitment"))
                    })
                })
        })
    {
        return Err(failed("Feedback proposal improperly admitted repair."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use elohim_epr_rea::{atom_cid, AgentRef, Intent, ReaVerb, ResourceSpec};

    #[test]
    fn a_probe_without_a_session_keys_its_claim_on_the_invocation_never_the_day() {
        let root = Path::new("/fixture");
        let probe = Probe {
            root,
            recorder: root,
            run: "run1".into(),
        };
        let no_session = |_: &str| None;
        let [invocation, claimed] = probe.runs_with("success", &no_session);
        assert_eq!(invocation, "success-run1");
        assert!(claimed.starts_with("invocation-"), "{claimed}");
        // The recorder keys a claim capture at its own clock; the key must not depend on it.
        let at = |unix_seconds| {
            super::super::claim::session_key(
                &|name| (name == super::super::claim::INVOCATION_VAR).then(|| invocation.clone()),
                unix_seconds,
            )
        };
        assert_eq!(claimed, at(0));
        assert_eq!(claimed, at(86_400 * 20_000 + 1));
        assert!(!at(86_400 * 20_000 + 1).starts_with("day-"));
        assert_ne!(claimed, probe.runs_with("refusal", &no_session)[1]);
    }

    #[test]
    fn proposal_scope_uses_the_native_field_and_rejects_extra_acts() {
        let root = tempfile::tempdir().expect("fixture");
        let occurrence = atom_cid(&"occurrence").expect("address");
        let other = atom_cid(&"other").expect("address");
        let mut store = LocalFlowStore::open(root.path()).expect("store");
        let mut intent = Intent {
            action: ReaVerb::Produce,
            raised_by: AgentRef("agent:probe@fixture".into()),
            in_scope_of: occurrence,
            resource_spec: ResourceSpec {
                classified_as: vec![other.to_string()],
                quantity: None,
            },
        };
        let cid = store
            .append(FlowRecord::Intent(intent.clone()))
            .expect("intent");
        assert!(check_proposal(root.path(), &cid.to_string(), &occurrence.to_string()).is_ok());
        assert!(check_proposal(root.path(), &cid.to_string(), &other.to_string()).is_err());
        intent.in_scope_of = other;
        store.append(FlowRecord::Intent(intent)).expect("extra act");
        assert!(check_proposal(root.path(), &cid.to_string(), &occurrence.to_string()).is_err());
    }
}
