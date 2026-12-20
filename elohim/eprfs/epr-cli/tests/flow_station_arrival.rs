//! Arrival names the session's stations (station-identity design, "Arrival names the session's
//! stations"; brief T7): the SessionStart headline pass writes rows keyed by claimant session, and
//! `epr flow stations --arrival` selects an arriving session's rows from them.
//!
//! A successor generation under real envelopes is in `session_envelope.rs`, beside the only
//! harness that opens and retires envelopes.
#![cfg(unix)]
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

const SESSION: &str = "arrival-fixture";
const PLAN: &str = "genesis/docs/superpowers/plans/delivery.md";
const OTHER_PLAN: &str = "genesis/docs/superpowers/plans/later.md";
const ARRIVAL: &str = ".eprfs/status/stations-arrival.json";

const RECIPES: &str = "version: 1\nrecipes:\n  - id: fixture\n    version: 1\n    description: Arrival fixture\n    stages:\n      - {name: spec, artifactKind: 'doc:spec', paths: ['genesis/docs/superpowers/specs/*.md']}\n      - {name: plan, artifactKind: 'doc:plan', paths: ['genesis/docs/superpowers/plans/*.md']}\n    edges: []\n";

fn habit(id: &str, active: bool) -> String {
    format!("---\nepr-habit-version: 1\nid: {id}\nstatus: red\nactive: {active}\ninvariant: Stations keep agents aligned\nretire-when: The design retires\nchecks: [echo fixture]\n---\n")
}

/// Stations A and B serve the active habit; Q serves a habit that is not active. A second plan
/// declares C under the active habit, after `delivery.md` in source order.
fn plan() -> String {
    "---\nid: delivery\nkind: work\nstatus: open\n---\n\n# Delivery\n\n## Stations\n\n\
     - [ ] **A — the first station of the work in flight** (serves in-flight)\n\nVerify: it holds.\n\n\
     - [ ] **B — the second station names what comes next after the first one lands** (serves in-flight)\n\nVerify: it holds.\n\n\
     - [ ] **Q — a quiet station** (serves quiet)\n\nVerify: it holds.\n"
        .to_string()
}

fn another_plan() -> String {
    "---\nid: another\nkind: work\nstatus: open\n---\n\n# Another\n\n\
     - [ ] **C — a station in another plan** (serves in-flight)\n\nVerify: it holds.\n"
        .to_string()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

struct Fixture {
    temporary: TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temporary = TempDir::new().unwrap();
        let root = temporary.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q"]);
        write(
            &root,
            ".epr-meta/repository.yaml",
            "version: 1\nagent: repo:fixture/arrival\n",
        );
        write(
            &root,
            ".epr-meta/in-flight.habit.md",
            &habit("in-flight", true),
        );
        write(&root, ".epr-meta/quiet.habit.md", &habit("quiet", false));
        write(&root, ".claude/epr-meta/recipes.yaml", RECIPES);
        write(&root, PLAN, &plan());
        write(&root, OTHER_PLAN, &another_plan());
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "fixture"]);
        let fixture = Self { temporary, root };
        fixture.ok(&["flow", "project", "--any-commit", "--json"]);
        fixture.ok(&[
            "actor",
            "claim",
            "--as",
            "agent:implementer@fixture",
            "--session",
            SESSION,
            "--json",
        ]);
        fixture
    }

    fn epr(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        for (name, _) in std::env::vars().filter(|(name, _)| {
            name.starts_with("ELOHIM_") || name.starts_with("EPR_") || name.starts_with("GIT_")
        }) {
            command.env_remove(name);
        }
        command
            .args(args)
            .current_dir(&self.root)
            .env("EPR_UNDER_TEST", "1")
            .env("XDG_CONFIG_HOME", self.temporary.path().join("config"))
            .env("XDG_CACHE_HOME", self.temporary.path().join("cache-home"))
            .env(
                "ELOHIM_DEVICE_KEY_FILE",
                self.temporary.path().join("absent-device"),
            )
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        let out = self.epr(args);
        assert!(
            out.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
    }

    fn text(&self, args: &[&str]) -> String {
        let out = self.epr(args);
        assert!(
            out.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn claim(&self, on: &str) -> Value {
        self.ok(&["flow", "claim", "--on", on, "--session", SESSION, "--json"])
    }

    /// `epr flow report --headline`. The fixture declares no bound registry, so the report itself
    /// refuses; the arrival pass runs before the report and leaves its rows regardless.
    fn headline(&self) -> String {
        let out = self.epr(&["flow", "report", "--headline"]);
        String::from_utf8(out.stdout).unwrap()
    }

    fn pass(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.root.join(ARRIVAL)).unwrap()).unwrap()
    }

    fn arrival(&self, session: &str) -> String {
        self.text(&["flow", "stations", "--arrival", "--session", session])
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// The headline pass writes one row per claimant session (the station's address, its document
/// and line, the standing claim's CID), the unclaimed count under the active habits with the next
/// station in context's order, and the time of the pass; nothing reaches stdout.
#[test]
fn the_headline_pass_writes_the_rows_keyed_by_claimant_session() {
    let fx = Fixture::new();
    let claim = fx.claim("in-flight/A");
    write(
        &fx.root,
        ".claude/epr-meta/measures.yaml",
        "measures-version: 1\nmeasures: []\n",
    );
    let before = now();
    let headline = fx.text(&["flow", "report", "--headline"]);
    assert!(!headline.contains("stations as of"), "{headline}");
    let pass = fx.pass();
    assert_eq!(pass["version"], "stations-arrival@2");
    let at = pass["at"].as_u64().unwrap();
    assert!(at >= before && at <= now(), "{pass}");
    let rows = pass["sessions"][SESSION].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{pass}");
    assert_eq!(rows[0]["address"], "in-flight/A");
    assert_eq!(rows[0]["path"], PLAN);
    assert_eq!(rows[0]["line"], 11);
    assert_eq!(rows[0]["commitment"], claim["commitment_cid"], "{claim}");
    assert_eq!(
        pass["unclaimed"]["activeHabits"],
        serde_json::json!(["in-flight"])
    );
    // B and C are open under the active habit; Q's habit is not active; A is claimed.
    assert_eq!(pass["unclaimed"]["count"], 2, "{pass}");
    assert_eq!(pass["unclaimed"]["next"]["address"], "in-flight/B");
    assert_eq!(pass["unclaimed"]["next"]["path"], PLAN);
}

/// The arriving session is shown its own claim, the pass's age, that the reading is this
/// device's, and the unclaimed count with the next station and the first words of its line.
#[test]
fn an_arriving_session_is_shown_its_station_and_the_next_one() {
    let fx = Fixture::new();
    fx.claim("in-flight/A");
    fx.headline();
    let text = fx.arrival(SESSION);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.len() <= 4, "{text}");
    assert!(lines[0].starts_with("stations as of "), "{text}");
    assert!(
        lines[0].ends_with(
            " s ago, from this device's ledger and what has folded from no other device yet:"
        ),
        "{text}"
    );
    assert!(
        text.contains(&format!("  yours: in-flight/A ({PLAN}:11)")),
        "{text}"
    );
    assert!(
        text.contains(
            "unclaimed under active habits (in-flight): 2 (held and out-of-scope stations not counted); next: in-flight/B — the second \
             station names what comes next after the first …"
        ),
        "{text}"
    );
    assert!(!text.contains("predecessor"), "{text}");
}

/// Another session's claim is never shown as this session's; a session with no claim is told so.
#[test]
fn another_sessions_claim_is_not_shown_as_yours() {
    let fx = Fixture::new();
    fx.claim("in-flight/A");
    fx.headline();
    let text = fx.arrival("someone-else");
    assert!(!text.contains("in-flight/A"), "{text}");
    assert!(
        text.contains("this session holds no station claim here"),
        "{text}"
    );
}

/// A station fulfilled since the pass still reads as the pass saw it, with the pass's age; the
/// next pass drops it.
#[test]
fn the_rows_are_the_pass_and_the_next_pass_refreshes_them() {
    let fx = Fixture::new();
    fx.claim("in-flight/A");
    fx.headline();
    let mut pass = fx.pass();
    pass["at"] = Value::from(pass["at"].as_u64().unwrap() - 412);
    std::fs::write(fx.root.join(ARRIVAL), serde_json::to_vec(&pass).unwrap()).unwrap();
    let text = fx.arrival(SESSION);
    assert!(text.starts_with("stations as of 41"), "{text}");
    assert!(text.contains("yours: in-flight/A"), "{text}");
    write(&fx.root, "reports/a.md", "# A\n\nDone.\n");
    fx.ok(&[
        "flow",
        "fulfill",
        "--on",
        "in-flight/A",
        "--report",
        "reports/a.md",
        "--status",
        "DONE",
        "--session",
        SESSION,
        "--json",
    ]);
    fx.headline();
    let text = fx.arrival(SESSION);
    assert!(!text.contains("yours:"), "{text}");
    assert!(fx.pass()["sessions"].as_object().unwrap().is_empty());
}

/// No pass yet, or a pass that cannot be read: one line, exit 0, never an error.
#[test]
fn an_absent_or_unreadable_pass_is_one_line_and_no_error() {
    let fx = Fixture::new();
    let text = fx.arrival(SESSION);
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(
        text.contains("no arrival pass on this device yet"),
        "{text}"
    );
    write(&fx.root, ARRIVAL, "{ not json");
    let text = fx.arrival(SESSION);
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(
        text.starts_with("stations: arrival pass unreadable"),
        "{text}"
    );
}

/// When the declarations cannot be read, the pass writes no rows and says why, and the arrival
/// line carries the reason rather than an empty reading.
#[test]
fn an_incomplete_declaration_set_writes_a_reason_and_no_rows() {
    let fx = Fixture::new();
    fx.claim("in-flight/A");
    std::os::unix::fs::symlink(
        fx.root.join("genesis/docs/superpowers/plans/missing.md"),
        fx.root.join("genesis/docs/superpowers/plans/ghost.md"),
    )
    .unwrap();
    fx.headline();
    let pass = fx.pass();
    assert!(pass["sessions"].as_object().unwrap().is_empty(), "{pass}");
    assert!(
        pass["unavailable"]
            .as_str()
            .is_some_and(|r| r.contains("ghost.md")),
        "{pass}"
    );
    let text = fx.arrival(SESSION);
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.contains("station declarations unavailable"), "{text}");
}

const CLUSTER_STATE: &str = "updated: 2026-12-10\nresources:\n  household-nodes:\n    role: the household mesh\n    available: true\n  absent-cap:\n    role: a capability that is down\n    available: false\n";

/// T7b: "next" and the unclaimed count leave out a station in a `held/` plan and one whose
/// `requires_env` the substrate does not satisfy, and the line says so.
#[test]
fn held_and_out_of_scope_stations_are_neither_next_nor_counted() {
    let fx = Fixture::new();
    write(
        &fx.root,
        "genesis/manifests/cluster-state.yaml",
        CLUSTER_STATE,
    );
    write(
        &fx.root,
        "genesis/docs/superpowers/held/plans/parked.md",
        "---\nid: parked\nkind: work\nstatus: open\n---\n\n# Parked\n\n\
         - [ ] **H — a station in a held plan** (serves in-flight)\n\nVerify: it holds.\n",
    );
    write(
        &fx.root,
        "genesis/docs/superpowers/plans/aaa-remote.md",
        "---\nid: remote\nkind: work\nstatus: open\nrequires_env: [absent-cap]\n---\n\n# Remote\n\n\
         - [ ] **R — a station the substrate cannot serve** (serves in-flight)\n\nVerify: it holds.\n",
    );
    fx.headline();
    let rows = fx.pass();
    assert_eq!(rows["unclaimed"]["count"], 3, "{rows}");
    assert_eq!(rows["unclaimed"]["excluded"], 2, "{rows}");
    assert_eq!(
        rows["unclaimed"]["next"]["address"], "in-flight/A",
        "{rows}"
    );
    let shown = fx.arrival(SESSION);
    assert!(
        shown.contains("unclaimed under active habits (in-flight): 3 (2 held or out of scope, not counted); next: in-flight/A"),
        "{shown}"
    );
}

// --- crossed records annotate and never suppress (integrator decision A) -------------------------

const SIBLING: &str = "did:key:z6MkSiblingOneForTheArrivalFixture";

fn reading(
    address: &str,
    claimed: bool,
    line: &str,
) -> elohim_epr_cli::flow::station_crossing::CrossedReading {
    elohim_epr_cli::flow::station_crossing::CrossedReading {
        address: address.into(),
        device: SIBLING.into(),
        served_by: vec![SIBLING.into()],
        recorded_state: claimed.then_some("claimed"),
        lines: vec![line.into()],
        claimed,
        complete_claim: false,
        provider: None,
        bound: true,
        store: "bafy-sibling-store".into(),
    }
}

/// The arrival lines a pass renders when every crossed claim it recorded still holds: the case
/// where an annotation is shown, which must still leave the count and `next` alone.
fn rendered(pass: &elohim_epr_cli::flow::arrival::Pass) -> String {
    use elohim_epr_cli::flow::arrival::{render_with, Generation};
    render_with(
        Some(Ok(serde_json::to_vec(pass).unwrap())),
        SESSION,
        &Generation::Live(SESSION.into()),
        pass.at,
        &|_| true,
    )
    .join("\n")
}

fn unclaimed_line(text: &str) -> String {
    text.lines()
        .find(|line| line.contains("unclaimed under active habits"))
        .unwrap_or_default()
        .to_string()
}

/// Codex's confirm review, scenario 1: a sender's standing claim on the next station, then a
/// second sender admitted later whose already-folded branch reveals a fork. Before, during and
/// after, the local count and `next` are what the local records alone give.
#[test]
fn a_fork_revealed_after_admission_leaves_the_count_and_next() {
    use elohim_epr_cli::flow::arrival::pass_with;
    let fx = Fixture::new();
    let local = pass_with(&fx.root, 1, &|_, _| Vec::new());
    assert_eq!(local.unclaimed.count, 3, "{local:?}");
    let next = local.unclaimed.next.clone().unwrap().address;
    assert_eq!(next, "in-flight/A");
    let standing = pass_with(&fx.root, 1, &|_, _| {
        vec![reading(&next, true, "claimed on z6MkSibl…")]
    });
    let forked = pass_with(&fx.root, 1, &|_, _| {
        vec![reading(&next, false, "contested on z6MkSibl…")]
    });
    for pass in [&standing, &forked] {
        assert_eq!(pass.unclaimed, local.unclaimed, "{pass:?}");
        assert_eq!(
            unclaimed_line(&rendered(pass)),
            unclaimed_line(&rendered(&local))
        );
    }
    assert_eq!(standing.crossed_claims.len(), 1);
    assert!(rendered(&standing).contains("also claimed on "));
    assert!(forked.crossed_claims.is_empty());
    assert!(!rendered(&forked).contains("claimed on "));
}

/// Codex's confirm review, scenario 2: the station was fulfilled here, and a sibling's stale
/// standing claim on the station that is now next never crossed its own fulfilment. The local
/// count and `next` stand; the stale claim is only an annotation.
#[test]
fn a_stale_crossed_claim_after_a_local_fulfilment_leaves_the_count_and_next() {
    use elohim_epr_cli::flow::arrival::pass_with;
    let fx = Fixture::new();
    fx.claim("in-flight/A");
    write(&fx.root, "reports/a.md", "# A\n\nDone.\n");
    fx.ok(&[
        "flow",
        "fulfill",
        "--on",
        "in-flight/A",
        "--report",
        "reports/a.md",
        "--status",
        "DONE",
        "--session",
        SESSION,
        "--json",
    ]);
    let local = pass_with(&fx.root, 1, &|_, _| Vec::new());
    assert_eq!(local.unclaimed.count, 2, "{local:?}");
    assert_eq!(
        local.unclaimed.next.as_ref().unwrap().address,
        "in-flight/B"
    );
    let stale = pass_with(&fx.root, 1, &|_, _| {
        vec![reading("in-flight/B", true, "claimed on z6MkSibl…")]
    });
    assert_eq!(stale.unclaimed, local.unclaimed, "{stale:?}");
    let text = rendered(&stale);
    assert_eq!(unclaimed_line(&text), unclaimed_line(&rendered(&local)));
    assert!(
        unclaimed_line(&text).contains("next: in-flight/B"),
        "{text}"
    );
    assert!(text.contains("also claimed on "), "{text}");
}

#[test]
fn presence_is_local_read_only_and_scoped_to_the_requested_station() {
    let fx = Fixture::new();
    fx.claim("in-flight/A");
    let log = fx.root.join(".eprfs/status/flows.jsonl");
    let before = std::fs::read(&log).unwrap();
    let snapshot = fx.ok(&["flow", "stations", "--presence", "--json"]);
    assert_eq!(snapshot["version"], "station-presence@1");
    assert_eq!(snapshot["localClaims"][0]["address"], "in-flight/A");
    assert_eq!(snapshot["localClaims"][0]["session"], SESSION);
    assert_eq!(snapshot["peers"], serde_json::json!([]));
    let other = fx.ok(&[
        "flow",
        "stations",
        "--presence",
        "--on",
        "in-flight/B",
        "--json",
    ]);
    assert_eq!(other["localClaims"], serde_json::json!([]));
    assert_eq!(std::fs::read(log).unwrap(), before);
}

#[test]
fn sprint_follows_a_claim_across_worktree_removal_and_refreshes_a_stale_pass() {
    let fx = Fixture::new();
    fx.headline();
    fx.claim("in-flight/A");
    assert!(fx.arrival(SESSION).contains("stale briefing"));
    let linked = fx.temporary.path().join("linked");
    let path = linked.to_str().unwrap();
    let fixture_command = git;
    fixture_command(&fx.root, &["worktree", "add", "-q", "--detach", path]);
    let view = fx.ok(&["flow", "stations", "--sprint", "--json", "--root", path]);
    let rows = view["stations"].as_array().unwrap();
    let a = rows.iter().find(|r| r["address"] == "in-flight/A").unwrap();
    assert_eq!(a["action"], "claimed");
    assert_eq!(a["contributions"][0]["session"], SESSION);
    assert!(rows.iter().any(|r| r["action"] == "available"));
    let fresh = fx.text(&[
        "flow",
        "stations",
        "--arrival",
        "--session",
        SESSION,
        "--refresh",
        "--root",
        path,
    ]);
    assert!(
        fresh.contains("yours:") && !fresh.contains("stale briefing"),
        "{fresh}"
    );
    fixture_command(&fx.root, &["worktree", "remove", path]);
    assert!(fx.arrival(SESSION).contains("in-flight/A"));
}
