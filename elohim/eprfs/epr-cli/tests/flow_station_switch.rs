//! The switch (design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`,
//! §15 landing 3): a habit's stations file declares its stations, every named plan line of that
//! habit is read by §8's table, and a station's lineage is read from the file's history (§7).
//!
//! Each test builds a scratch repository and commits the revisions it reads. The first seven are
//! the last seven scenes of `genesis/a2o/features/devflow/station-identity.feature`; then one per
//! row of §8's table, one per row of §7's, and one per decision the modules name.
#![cfg(unix)]
use elohim_epr_cli::flow::{self, stations};
use elohim_epr_rea::{FlowRecord, FlowStore, SidecarFlowStore};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

const HABIT: &str = "alpha";
const OTHER: &str = "beta";
const PLAN: &str = "genesis/docs/superpowers/plans/switch.md";
const HELD_PLAN: &str = "genesis/docs/superpowers/held/plans/held.md";
const ATOM: &str = ".epr-meta/alpha.habit.md";
const FILE: &str = ".epr-meta/alpha.stations.md";
const SESSION: &str = "switch-fixture";
const REVIEW_SESSION: &str = "switch-review";
const ACCEPT_SESSION: &str = "switch-accept";

const RECIPES: &str = "version: 1\nrecipes:\n  - id: fixture\n    version: 1\n    description: Station fixture\n    stages:\n      - {name: spec, artifactKind: 'doc:spec', paths: ['genesis/docs/superpowers/specs/*.md']}\n      - {name: plan, artifactKind: 'doc:plan', paths: ['genesis/docs/superpowers/plans/*.md']}\n    edges: []\n";

fn habit_atom(id: &str) -> String {
    format!("---\nepr-habit-version: 1\nid: {id}\nstatus: red\nactive: true\ninvariant: Stations keep their records\nretire-when: The design retires\nchecks: [echo fixture]\n---\n")
}

/// A stations file of `HABIT` at `version` with `body`.
fn file(version: u32, body: &str) -> String {
    format!("---\nepr-stations-version: 1\nhabit: {HABIT}\nversion: {version}\n---\n\n{body}")
}

/// A live station block.
fn station(name: &str, title: &str) -> String {
    format!("- **{name}** — {title}\n\n")
}

fn station_was(name: &str, title: &str, was: &str) -> String {
    format!("- **{name}** — {title}\n\n  Was: {was}\n\n")
}

/// A plan whose station lines serve `HABIT`.
fn plan(lines: &[&str]) -> String {
    let mut body = String::from("---\nid: switch\nkind: work\nstatus: open\n---\n\n# Switch\n\n");
    for line in lines {
        body.push_str(line);
        body.push_str("\n\n");
    }
    body
}

fn line(name: &str, title: &str) -> String {
    format!("- [ ] **{name}** — {title} (serves {HABIT})")
}

fn git(root: &Path, args: &[&str]) -> String {
    let mut command = elohim_epr_cli::process::build_command("git", args, root, &[]);
    let out = command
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
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

struct Fixture {
    temporary: TempDir,
    root: PathBuf,
}

impl Fixture {
    /// A repository with habits `alpha` and `beta`, the recipes and `plan`, committed.
    fn new(plan_text: &str) -> Self {
        let temporary = TempDir::new().unwrap();
        let root = temporary.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q"]);
        write(
            &root,
            ".epr-meta/repository.yaml",
            "version: 1\nagent: repo:fixture/switch\n",
        );
        for id in [HABIT, OTHER] {
            write(&root, &format!(".epr-meta/{id}.habit.md"), &habit_atom(id));
        }
        write(&root, ".claude/epr-meta/recipes.yaml", RECIPES);
        write(&root, PLAN, plan_text);
        let fixture = Self { temporary, root };
        fixture.commit("fixture");
        fixture.ok(&[
            "actor",
            "claim",
            "--as",
            "agent:implementer@claude-opus-5-5",
            "--session",
            SESSION,
            "--json",
        ]);
        fixture
    }

    fn commit(&self, message: &str) -> String {
        git(&self.root, &["add", "-A"]);
        git(&self.root, &["commit", "-qm", message]);
        git(&self.root, &["rev-parse", "HEAD"])
    }

    fn put(&self, path: &str, text: &str) {
        write(&self.root, path, text);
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
            "{args:?}: {} {}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn refused(&self, args: &[&str]) -> String {
        let out = self.epr(args);
        assert!(
            !out.status.success(),
            "{args:?} should be refused: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        )
    }

    fn claim(&self, on: &str) -> Value {
        self.ok(&["flow", "claim", "--on", on, "--session", SESSION, "--json"])
    }

    fn fulfil(&self, on: &str) -> Value {
        self.put("reports/r.md", "# Report\n\nDone.\n");
        self.ok(&[
            "flow",
            "fulfill",
            "--on",
            on,
            "--report",
            "reports/r.md",
            "--status",
            "DONE",
            "--session",
            SESSION,
            "--json",
        ])
    }

    fn reading(&self, path: &str) -> flow::reconciliation::Reconciliation {
        flow::context::context(&self.root, path)
            .unwrap()
            .reconciliation
    }

    fn json(&self, path: &str) -> Value {
        self.ok(&["flow", "context", path, "--json"])
    }

    fn text(&self, path: &str) -> String {
        let out = self.epr(&["flow", "context", path]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn records(&self) -> Vec<(cid::Cid, FlowRecord)> {
        SidecarFlowStore::open(&self.root)
            .unwrap()
            .records()
            .unwrap()
    }

    fn declared(&self) -> stations::Declared {
        stations::declared(&self.root)
    }

    /// Register `as_` for `session`; returns the claim's CID.
    fn actor(&self, as_: &str, session: &str) -> String {
        self.ok(&[
            "actor",
            "claim",
            "--as",
            as_,
            "--session",
            session,
            "--json",
        ])["recordCid"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// An approving technical review of `commitment` by `session`; returns the note's CID.
    fn review(&self, commitment: &str, session: &str) -> String {
        self.ok(&[
            "flow",
            "note",
            "--on",
            commitment,
            "--kind",
            "verdict",
            "--verdict",
            "approved",
            "--reason",
            "technical review passed",
            "--session",
            session,
            "--json",
        ])["record_cid"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// Claim `name`, fulfil it, review it from another session, appoint an independent acceptor
    /// and accept it: returns the commitment's CID.
    fn accept(&self, name: &str) -> String {
        self.accept_at(&address(name))
    }

    /// [`Self::accept`] for a station at any address, a qualified habit's included.
    fn accept_at(&self, address: &str) -> String {
        let acceptor = self.actor("agent:acceptor@claude-opus-5-5", ACCEPT_SESSION);
        self.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
        let claim = self.claim(address);
        let on = commitment(&claim);
        let delivered = self.fulfil(address);
        let review = self.review(&on, REVIEW_SESSION);
        let appointment = self.ok(&[
            "flow",
            "note",
            "--on",
            &on,
            "--kind",
            "ruling",
            "--reason",
            "appoint an independent acceptor",
            "--appoint",
            &acceptor,
            "--json",
        ])["record_cid"]
            .as_str()
            .unwrap()
            .to_string();
        let report = serde_json::json!({
            "intent": "the station does what it says", "revision": "fixture",
            "environment": "isolated repository", "actions": ["read the report"],
            "observations": ["it holds"], "limitations": [],
            "evidence": [{"path": "reports/r.md", "cid": delivered["evidence"]}],
        });
        self.put("acceptance.json", &report.to_string());
        self.ok(&[
            "flow",
            "note",
            "--on",
            &on,
            "--kind",
            "verdict",
            "--verdict",
            "approved",
            "--reason",
            "used it against its intent",
            "--purpose",
            "acceptance",
            "--appointment",
            &appointment,
            "--fulfillment",
            delivered["record_cid"].as_str().unwrap(),
            "--review",
            &review,
            "--report",
            "acceptance.json",
            "--session",
            ACCEPT_SESSION,
            "--json",
        ]);
        on
    }

    fn ledger_bytes(&self) -> Vec<u8> {
        std::fs::read(self.root.join(".eprfs/status/flows.jsonl")).unwrap()
    }
}

fn address(name: &str) -> String {
    format!("{HABIT}/{name}")
}

/// The assertion of `address` in a reading.
fn assertion<'a>(
    reading: &'a flow::reconciliation::Reconciliation,
    address: &str,
) -> &'a flow::reconciliation::Assertion {
    reading
        .assertions
        .iter()
        .find(|a| a.gap_id.as_deref() == Some(address))
        .unwrap_or_else(|| {
            panic!(
                "no assertion {address} in {:?}",
                reading
                    .assertions
                    .iter()
                    .map(|a| a.gap_id.clone())
                    .collect::<Vec<_>>()
            )
        })
}

fn state(reading: &flow::reconciliation::Reconciliation, address: &str) -> String {
    assertion(reading, address)
        .authored_state
        .clone()
        .unwrap_or_default()
}

fn plan_line<'a>(
    reading: &'a flow::reconciliation::Reconciliation,
    name: &str,
) -> &'a stations::PlanLine {
    reading
        .lines
        .iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no plan line {name}"))
}

fn commitment(claim: &Value) -> String {
    claim["commitment_cid"].as_str().unwrap().to_string()
}

// ── The story's last seven scenes ──────────────────────────────────────────────────────────

/// Scene: a station declared in its stations file is listed under its habit with the file and the
/// line, and the plan line that names it is shown as a reference.
#[test]
fn scene_a_station_declared_in_its_stations_file_is_listed_under_its_habit() {
    let fx = Fixture::new(&plan(&[&line("S", "the station is built")]));
    fx.put(FILE, &file(1, &station("S", "the station is built")));
    fx.commit("declare S");
    let on_atom = fx.reading(ATOM);
    let row = assertion(&on_atom, &address("S"));
    let at = row.station.as_ref().unwrap();
    assert_eq!((at.path.as_str(), at.line), (FILE, 7));
    let on_plan = fx.reading(PLAN);
    let reference = plan_line(&on_plan, "S");
    assert_eq!(reference.reading, "reference");
    assert!(reference.differs.is_none(), "same title");
    assert_eq!(state(&on_plan, &address("S")), "open");
    assert!(fx.text(PLAN).contains("reference"));
}

/// Scene: moving a plan's stations into a new stations file keeps their records, and after the
/// seal nothing reads stale. Every adopted station keeps its intent (identity unmoved), the
/// habit's stations declared in another plan move with it, and A keeps its claim, its delivery
/// and its approving review.
#[test]
fn scene_moving_a_plans_stations_into_a_new_file_keeps_records_and_reads_no_stale() {
    let second = "genesis/docs/superpowers/plans/second.md";
    let fx = Fixture::new(&plan(&[
        &line("A", "the first station"),
        "  Verify: the first check passes.",
        &line("B", "the second station"),
    ]));
    fx.put(second, &plan(&[&line("C", "the third station")]));
    fx.commit("second plan");
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let claim = fx.claim(&address("A"));
    let delivered = fx.fulfil(&address("A"));
    let review = fx.review(&commitment(&claim), REVIEW_SESSION);
    let claim_c = fx.claim(&address("C"));
    fx.commit("delivered");
    let intent = |fx: &Fixture, path: &str, name: &str| {
        assertion(&fx.reading(path), &address(name)).intent.clone()
    };
    let before: Vec<_> = [(PLAN, "A"), (PLAN, "B"), (second, "C")]
        .iter()
        .map(|(path, name)| intent(&fx, path, name))
        .collect();
    let adopted = fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(adopted["habits"][0]["created"], true, "{adopted}");
    let mut declared: Vec<&str> = adopted["habits"][0]["declared"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    declared.sort_unstable();
    assert_eq!(
        declared,
        ["A", "B", "C"],
        "the habit's stations of every plan move together"
    );
    let written = std::fs::read_to_string(fx.root.join(FILE)).unwrap();
    assert!(written.contains("version: 1"), "{written}");
    assert!(written.contains("- **A** — the first station\n\n  Verify: the first check passes."));
    let moved = std::fs::read_to_string(fx.root.join(PLAN)).unwrap();
    assert!(
        !moved.contains("Verify:"),
        "the Verify: paragraph moved: {moved}"
    );
    assert!(
        moved.contains("**A** — the first station (serves alpha)"),
        "the line stays: {moved}"
    );
    fx.commit("adopt");
    let after: Vec<_> = [(PLAN, "A"), (PLAN, "B"), (second, "C")]
        .iter()
        .map(|(path, name)| intent(&fx, path, name))
        .collect();
    assert_eq!(after, before, "identity unmoved for every adopted station");
    let reading = fx.reading(PLAN);
    assert_eq!(plan_line(&reading, "A").reading, "reference");
    assert!(
        state(&reading, &address("A")).contains("stale"),
        "stale until sealed"
    );
    assert!(state(&fx.reading(second), &address("C")).contains("stale"));
    let sealed = fx.ok(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
        "--json",
    ]);
    let rows = sealed["rows"].as_array().unwrap();
    for name in ["A", "C"] {
        let row = rows
            .iter()
            .find(|r| r["station"] == address(name))
            .unwrap_or_else(|| panic!("{name} sealed: {sealed}"));
        assert_eq!(row["reading"], "cleared", "{sealed}");
    }
    let reading = fx.reading(PLAN);
    let a = assertion(&reading, &address("A"));
    assert_eq!(a.authored_state.as_deref(), Some("fulfilled"));
    assert_eq!(a.commitments[0].commitment, commitment(&claim));
    assert!(
        a.commitments[0]
            .fulfillments
            .iter()
            .any(|f| f.contains(delivered["record_cid"].as_str().unwrap())),
        "the delivery stays: {:?}",
        a.commitments[0].fulfillments
    );
    assert!(
        a.commitments[0]
            .technical_reviews
            .iter()
            .any(|r| r.contains(&review)),
        "the approving review stays: {:?}",
        a.commitments[0].technical_reviews
    );
    assert!(a.issues.is_empty(), "{:?}", a.issues);
    assert!(reading.historical_candidates.is_empty());
    let c_reading = fx.reading(second);
    let c = assertion(&c_reading, &address("C"));
    assert_eq!(c.authored_state.as_deref(), Some("claimed"));
    assert_eq!(c.commitments[0].commitment, commitment(&claim_c));
}

/// Scene: a renamed station (`A1` with `Was: A`) shows A's claim as made when named A, and reads
/// stale until a ruling clears it.
#[test]
fn scene_a_renamed_station_shows_the_claim_as_made_when_named_a_and_reads_stale() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "the station is built")));
    fx.commit("v1");
    let claim = fx.claim(&address("A"));
    fx.put(
        FILE,
        &file(2, &station_was("A1", "the station is built", "A")),
    );
    fx.commit("v2: rename");
    let reading = fx.reading(ATOM);
    let a1 = assertion(&reading, &address("A1"));
    let carried = a1
        .commitments
        .iter()
        .find(|c| c.commitment == commitment(&claim))
        .expect("A's claim is A1's");
    assert_eq!(
        carried.lineage.as_deref(),
        Some("as made when named alpha/A")
    );
    let state = a1.authored_state.clone().unwrap();
    assert!(
        state.starts_with("claimed") && state.contains("stale"),
        "{state}"
    );
    assert!(fx.text(ATOM).contains("as made when named alpha/A"));
    // A ruling from a registered session, carrying the new words, clears the stale reading.
    let digest = fx.declared().find(&address("A1")).unwrap().wording.clone();
    fx.ok(&[
        "flow",
        "note",
        "--on",
        &commitment(&claim),
        "--kind",
        "ruling",
        "--reason",
        "checked against the renamed station",
        "--wording",
        &digest,
        "--session",
        SESSION,
        "--json",
    ]);
    assert_eq!(state_of(&fx, ATOM, "A1"), "claimed");
}

fn state_of(fx: &Fixture, path: &str, name: &str) -> String {
    state(&fx.reading(path), &address(name))
}

/// Scene: splitting A into A1 and A2 shows A's records under each as history it descends from;
/// neither is fulfilled; A1 can then be claimed.
#[test]
fn scene_a_split_station_shows_history_it_descends_from_and_can_be_claimed() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "the station is built")));
    fx.commit("v1");
    let claim = fx.claim(&address("A"));
    fx.fulfil(&address("A"));
    fx.put(
        FILE,
        &file(
            2,
            &format!(
                "{}{}",
                station_was("A1", "the first half", "A"),
                station_was("A2", "the second half", "A")
            ),
        ),
    );
    fx.commit("v2: split");
    let reading = fx.reading(ATOM);
    for name in ["A1", "A2"] {
        let row = assertion(&reading, &address(name));
        let history = row
            .commitments
            .iter()
            .find(|c| c.commitment == commitment(&claim))
            .unwrap_or_else(|| panic!("A's claim is history under {name}"));
        assert_eq!(history.lineage.as_deref(), Some("descends from alpha/A"));
        assert!(history.history.is_some(), "listed as history");
        assert_eq!(
            row.authored_state.as_deref(),
            Some("open"),
            "{name} not fulfilled"
        );
    }
    fx.claim(&address("A1"));
    assert_eq!(state_of(&fx, ATOM, "A1"), "claimed");
}

/// Scene: a plan line naming a station its habit's file never declared reads `proposal`, prints
/// the command that declares it, and a claim on it is refused saying it is not declared.
#[test]
fn scene_a_proposal_prints_the_declare_command_and_its_claim_is_refused() {
    let fx = Fixture::new(&plan(&[&line("Z", "a proposed station @requires:gpu")]));
    fx.put(FILE, &file(1, &station("A", "the station is built")));
    fx.commit("v1");
    let reading = fx.reading(PLAN);
    let z = plan_line(&reading, "Z");
    assert_eq!(z.reading, "proposal");
    assert_eq!(
        z.command.as_deref(),
        Some("epr flow station add alpha/Z --title 'a proposed station' --requires gpu")
    );
    assert!(fx
        .text(PLAN)
        .contains("declare it: epr flow station add alpha/Z"));
    let refused = fx.refused(&["flow", "claim", "--on", &address("Z"), "--session", SESSION]);
    assert!(
        refused.contains("station `alpha/Z` is not declared"),
        "{refused}"
    );
    assert!(
        refused.contains("epr flow station add alpha/Z"),
        "{refused}"
    );
}

/// Scene: adding a station without raising the version is refused at push, in seconds.
#[test]
fn scene_adding_a_station_without_raising_the_version_is_refused_at_push() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "the station is built")));
    let base = fx.commit("v1");
    fx.put(
        FILE,
        &file(
            1,
            &format!(
                "{}{}",
                station("A", "the station is built"),
                station("B", "b")
            ),
        ),
    );
    let tip = fx.commit("B, version unchanged");
    let started = std::time::Instant::now();
    let out = fx.epr(&["flow", "station", "check", &format!("{base}..{tip}")]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("version"), "{text}");
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
}

/// Scene: deleting a claimed station B and raising the version is refused at push naming B; the
/// station and its claim are still shown, and no record of B is listed as an orphan.
#[test]
fn scene_deleting_a_claimed_station_is_refused_and_its_claim_stays_shown() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("A", "a"), station("B", "b"))),
    );
    let base = fx.commit("v1");
    let claim = fx.claim(&address("B"));
    fx.put(FILE, &file(2, &station("A", "a")));
    let tip = fx.commit("drop B");
    let out = fx.epr(&["flow", "station", "check", &format!("{base}..{tip}")]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("`B`"), "{text}");
    let reading = fx.reading(ATOM);
    let b = assertion(&reading, &address("B"));
    assert_eq!(b.commitments[0].commitment, commitment(&claim));
    assert!(b
        .naming
        .as_deref()
        .unwrap()
        .contains("refers to alpha/B, since removed"));
    assert!(reading
        .historical_candidates
        .iter()
        .all(|c| c.record != commitment(&claim)));
}

// ── §8: one test per row of the table ──────────────────────────────────────────────────────

/// Rows 1 to 3 are the first slice's: an unnamed line is a draft, a named line whose habit does
/// not resolve is unplaced, and a habit with no file is declared by its plan line, read as before.
#[test]
fn row_unnamed_unplaced_and_plan_declared_read_as_the_first_slice_built_them() {
    let fx = Fixture::new(&plan(&[
        "- [ ] an unnamed working item",
        "- [ ] **Q** — a station of no habit (serves nobody)",
        &format!("- [ ] **P** — a plan-declared station (serves {OTHER})"),
    ]));
    let declared = fx.declared();
    assert!(declared.files.is_empty() && declared.lines.is_empty());
    let p = declared.find(&format!("{OTHER}/P")).unwrap();
    assert!(p.declaration.is_none());
    assert_eq!(p.path, PLAN);
    assert!(declared.unplaced.iter().any(|u| u.path == PLAN));
    let json = fx.json(PLAN);
    assert!(
        json["reconciliation"].get("lines").is_none(),
        "no new field"
    );
    assert!(
        json["reconciliation"].get("files").is_none(),
        "no new field"
    );
}

/// Row: the habit's file does not parse — `unreadable declaration`, and not claimable.
#[test]
fn row_a_file_that_does_not_parse_reads_unreadable_declaration() {
    let fx = Fixture::new(&plan(&[&line("A", "a")]));
    fx.put(FILE, "---\nhabit: alpha\n---\n");
    fx.commit("broken file");
    let reading = fx.reading(PLAN);
    assert!(plan_line(&reading, "A")
        .reading
        .starts_with("unreadable declaration"));
    let refused = fx.refused(&["flow", "claim", "--on", &address("A"), "--session", SESSION]);
    assert!(refused.contains("unreadable declaration"), "{refused}");
}

/// Row: a live station — `reference`, and `differs from the declaration` when the title or the
/// line's own tags differ; the `(serves …)` suffix and a tagless line's tags are not compared (S1).
#[test]
fn row_a_live_station_reads_reference_and_differs_when_its_words_differ() {
    let fx = Fixture::new(&plan(&[
        &line("A", "the station is built"),
        &line("B", "another title"),
        &line("C", "tagged @requires:gpu"),
        &line("D", "tagless"),
    ]));
    fx.put(
        FILE,
        &file(
            1,
            &format!(
                "{}{}{}{}",
                station("A", "the station is built"),
                station("B", "b"),
                station("C", "tagged @requires:tpu"),
                station("D", "tagless @requires:gpu")
            ),
        ),
    );
    fx.commit("v1");
    let reading = fx.reading(PLAN);
    assert!(plan_line(&reading, "A").differs.is_none());
    assert_eq!(
        plan_line(&reading, "B").differs.as_deref(),
        Some("differs from the declaration (title)")
    );
    assert_eq!(
        plan_line(&reading, "C").differs.as_deref(),
        Some("differs from the declaration (@requires: tags)")
    );
    assert!(
        plan_line(&reading, "D").differs.is_none(),
        "no tags of its own"
    );
    // The same canonical byte comparison adopt makes (§8): `**E — short** and more` rewrites to
    // the title `**short** and more`, so a hand-made `short and more` differs, and
    // `**F — title**` rewrites to `title`, so `title` does not.
    let fx = Fixture::new(&plan(&[
        "- [ ] **E — short** and more (serves alpha)",
        "- [ ] **F — title** (serves alpha)",
        "- [ ] **G** — t (serves alpha) @requires:x  ",
    ]));
    fx.put(
        FILE,
        &file(
            1,
            &format!(
                "{}{}{}",
                station("E", "short and more"),
                station("F", "title"),
                station("G", "t @requires:x  ")
            ),
        ),
    );
    fx.commit("v1");
    let reading = fx.reading(PLAN);
    assert_eq!(
        plan_line(&reading, "E").differs.as_deref(),
        Some("differs from the declaration (title)")
    );
    assert!(plan_line(&reading, "F").differs.is_none());
    // Confirmation review 2, item 2: identical words with trailing whitespace after the tags.
    assert!(plan_line(&reading, "G").differs.is_none());
}

/// Row: a retired station — `refers to a retired station`; the station is shown under its habit
/// as `retired: <reason>`, and an open claim on it reads `claim on a retired station`.
#[test]
fn row_a_retired_station_is_referred_to_and_its_claim_is_named() {
    let fx = Fixture::new(&plan(&[&line("B", "b")]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("A", "a"), station("B", "b"))),
    );
    fx.commit("v1");
    fx.claim(&address("B"));
    fx.put(
        FILE,
        &file(
            2,
            &format!(
                "{}## Retired\n\n- **B** — no longer needed\n",
                station("A", "a")
            ),
        ),
    );
    fx.commit("retire B");
    assert_eq!(
        plan_line(&fx.reading(PLAN), "B").reading,
        "refers to a retired station"
    );
    let on_atom = fx.reading(ATOM);
    let b = assertion(&on_atom, &address("B"));
    assert_eq!(b.naming.as_deref(), Some("retired: no longer needed"));
    assert!(b.issues.iter().any(|i| i == "claim on a retired station"));
}

/// Row: a name removed earlier — `refers to <old>, now <successors>`, recursively, with a retired
/// successor dropped, and `refers to <old>, since retired` when every successor was retired.
#[test]
fn row_a_removed_name_refers_to_its_successors() {
    let fx = Fixture::new(&plan(&[&line("A", "a"), &line("X", "x")]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("A", "a"), station("X", "x"))),
    );
    fx.commit("v1");
    fx.put(
        FILE,
        &file(
            2,
            &format!(
                "{}{}{}",
                station_was("A1", "a1", "A"),
                station_was("A2", "a2", "A"),
                station_was("X1", "x1", "X")
            ),
        ),
    );
    fx.commit("v2");
    fx.put(
        FILE,
        &file(
            3,
            &format!(
                "{}{}{}## Retired\n\n- **X1** — dropped\n",
                station("A1", "a1"),
                station_was("A3", "a3", "A2"),
                ""
            ),
        ),
    );
    fx.commit("v3");
    let reading = fx.reading(PLAN);
    assert_eq!(
        plan_line(&reading, "A").reading,
        "refers to alpha/A, now alpha/A1, alpha/A3"
    );
    assert_eq!(
        plan_line(&reading, "X").reading,
        "refers to alpha/X, since retired"
    );
}

/// Row: a name in no revision — `proposal`, counted as a draft by its typed box in placement,
/// while a reference is counted once, at the declaration.
#[test]
fn row_a_proposal_is_a_draft_and_a_station_is_counted_once_at_its_declaration() {
    let fx = Fixture::new(&plan(&[&line("A", "a"), &line("Z", "z")]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.put(
        "genesis/docs/superpowers/plans/second.md",
        &plan(&[&line("A", "a")]),
    );
    fx.commit("v1");
    let report = flow::placement::placement(&fx.root, None).unwrap();
    let row = |doc: &str| report.gaps.per_doc.iter().find(|r| r.doc == doc).cloned();
    let plan_row = row(PLAN).unwrap();
    assert_eq!(plan_row.open, 1, "Z as a draft; A not counted here");
    let second = row("genesis/docs/superpowers/plans/second.md");
    assert!(
        second.is_none_or(|r| r.open + r.claimed + r.blocked + r.stale == 0),
        "a plan of references counts nothing"
    );
    assert_eq!(row(FILE).unwrap().open, 1, "A counted once, at its file");
}

// ── §7: one test per row of the lineage table ──────────────────────────────────────────────

/// `continues`: a single `Was: P`, P live in the parent and in no list now, no other station
/// born naming P — the station reads `formerly P`, and the old address resolves to it (the seam a
/// mapping is read through; a mapping followed across a rename is
/// `tests/flow_station_mapping.rs`'s `a_mapping_follows_its_station_across_a_rename`).
#[test]
fn lineage_continues_reads_formerly_and_resolves_the_old_address() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.put(FILE, &file(2, &station_was("A1", "a", "A")));
    fx.commit("v2");
    let declared = fx.declared();
    let a1 = declared.find(&address("A1")).unwrap();
    let lineage = &a1.declaration.as_ref().unwrap().lineage;
    assert_eq!(lineage.len(), 1);
    assert_eq!(lineage[0].relation.label(), "formerly");
    assert_eq!(lineage[0].station, address("A"));
    // The lineage seam a mapping is read through.
    let resolved = declared.resolve(&address("A"));
    assert_eq!(resolved.now.map(|s| s.address.clone()), Some(address("A1")));
}

/// `descends from`: two stations born naming P — neither continues it; a mapping to P is shown
/// under both.
#[test]
fn lineage_two_stations_naming_one_predecessor_descend_from_it() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.put(
        FILE,
        &file(
            2,
            &format!(
                "{}{}",
                station_was("A1", "a1", "A"),
                station_was("A2", "a2", "A")
            ),
        ),
    );
    fx.commit("v2");
    let declared = fx.declared();
    for name in ["A1", "A2"] {
        let lineage = &declared
            .find(&address(name))
            .unwrap()
            .declaration
            .as_ref()
            .unwrap()
            .lineage;
        assert_eq!(lineage[0].relation.label(), "descends from", "{name}");
    }
    let resolved = declared.resolve(&address("A"));
    assert!(resolved.now.is_none());
    assert_eq!(resolved.under, vec![address("A1"), address("A2")]);
}

/// `descends from`: P is still listed in the file (here, retired) — the station descends.
#[test]
fn lineage_a_predecessor_still_listed_is_descended_from() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.put(
        FILE,
        &file(
            2,
            &format!(
                "{}## Retired\n\n- **A** — replaced\n",
                station_was("A1", "a1", "A")
            ),
        ),
    );
    fx.commit("v2");
    let lineage = fx
        .declared()
        .find(&address("A1"))
        .unwrap()
        .declaration
        .clone()
        .unwrap()
        .lineage;
    assert_eq!(lineage[0].relation.label(), "descends from");
}

/// `unknown predecessor`: a `Was:` naming nothing ever live (reachable only past the push check,
/// so the working tree's file is read as the next revision).
#[test]
fn lineage_a_was_naming_nothing_reads_unknown_predecessor() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.put(
        FILE,
        &file(
            2,
            &format!("{}{}", station("A", "a"), station_was("N", "n", "Ghost")),
        ),
    );
    let declared = fx.declared();
    let n = declared.find(&address("N")).unwrap();
    let d = n.declaration.as_ref().unwrap();
    assert_eq!(d.lineage[0].relation.label(), "unknown predecessor");
    assert!(
        d.uncommitted,
        "the working tree's file is read as the next revision"
    );
    assert_eq!(d.revision, "uncommitted");
}

/// `unresolved`: the birth revision is not in a cut-short clone's history.
#[test]
fn lineage_in_a_cut_short_clone_reads_unresolved() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.put(FILE, &file(2, &station_was("A1", "a1", "A")));
    fx.commit("v2");
    let shallow = fx.temporary.path().join("shallow");
    let url = format!("file://{}", fx.root.display());
    git(
        fx.temporary.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "1",
            &url,
            shallow.to_str().unwrap(),
        ],
    );
    let declared = stations::declared(&shallow);
    let a1 = declared.find(&address("A1")).unwrap();
    let lineage = &a1.declaration.as_ref().unwrap().lineage;
    assert_eq!(lineage[0].relation.label(), "unresolved", "{lineage:?}");
}

/// A revision that does not parse is passed over: lineage reads across it.
#[test]
fn lineage_passes_over_a_revision_that_does_not_parse() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.put(FILE, "---\nhabit: alpha\n---\nbroken\n");
    fx.commit("broken");
    fx.put(FILE, &file(2, &station_was("A1", "a1", "A")));
    fx.commit("v2");
    let declared = fx.declared();
    let file = declared.files.iter().find(|f| f.habit == HABIT).unwrap();
    assert_eq!(file.passed_over.len(), 1);
    let lineage = &declared
        .find(&address("A1"))
        .unwrap()
        .declaration
        .as_ref()
        .unwrap()
        .lineage;
    assert_eq!(lineage[0].relation.label(), "formerly");
}

/// An uncommitted file is read as the next revision: its new station reads `uncommitted` and is
/// not claimable until the file is committed (S2).
#[test]
fn an_uncommitted_station_is_listed_and_not_claimable() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.put(
        FILE,
        &file(2, &format!("{}{}", station("A", "a"), station("B", "b"))),
    );
    let reading = fx.reading(ATOM);
    assert!(assertion(&reading, &address("B"))
        .naming
        .as_deref()
        .unwrap()
        .starts_with("uncommitted"));
    let refused = fx.refused(&["flow", "claim", "--on", &address("B"), "--session", SESSION]);
    assert!(refused.contains("differs from HEAD"), "{refused}");
    let refused = fx.refused(&["flow", "claim", "--on", &address("A"), "--session", SESSION]);
    assert!(refused.contains("commit the stations file"), "{refused}");
    fx.commit("v2");
    fx.claim(&address("B"));
}

// ── The claim's pin, checks and verbs ──────────────────────────────────────────────────────

/// A claim pins `spec:` and `declared-in:<path>:<line>`; it reads `habit:alpha@1`, then
/// `claimed against @1` once the file moves on; a claim made before the file reads `unpinned`.
#[test]
fn a_claim_pins_its_spec_and_reads_against_later_versions() {
    let fx = Fixture::new(&plan(&[&line("U", "u")]));
    fx.claim(&address("U"));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("A", "a"), station("U", "u"))),
    );
    fx.commit("v1");
    let claim = fx.claim(&address("A"));
    let records = fx.records();
    let c = records
        .iter()
        .find_map(|(cid, r)| match r {
            FlowRecord::Commitment(c) if cid.to_string() == commitment(&claim) => Some(c.clone()),
            _ => None,
        })
        .unwrap();
    let slots = &c.resource_spec.classified_as;
    assert!(
        slots.iter().any(|s| s == &format!("declared-in:{FILE}:7")),
        "{slots:?}"
    );
    assert!(slots.iter().any(|s| s.starts_with("spec:")), "{slots:?}");
    let spec = |fx: &Fixture, name: &str| {
        assertion(&fx.reading(ATOM), &address(name)).commitments[0]
            .spec
            .clone()
    };
    assert_eq!(spec(&fx, "A").as_deref(), Some("habit:alpha@1"));
    assert_eq!(spec(&fx, "U").as_deref(), Some("unpinned"));
    fx.put(
        FILE,
        &file(
            2,
            &format!(
                "{}{}{}",
                station("A", "a"),
                station("U", "u"),
                station("C", "c")
            ),
        ),
    );
    fx.commit("v2");
    assert_eq!(spec(&fx, "A").as_deref(), Some("claimed against @1"));
}

/// A pin no revision of this tree derives reads `declared outside this tree's history`.
#[test]
fn a_pin_from_another_history_reads_declared_outside() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    let declared = fx.declared();
    let a = declared.find(&address("A")).unwrap();
    let foreign =
        vec!["spec:bafkreiaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string()];
    assert_eq!(
        flow::station_files::pin_reading(a, &foreign),
        "declared outside this tree's history"
    );
}

/// `Checks:` print the command that runs each, `unknown check` for one that names nothing, and a
/// `Verify:` with no `Checks:` reads `checked by reading only`.
#[test]
fn checks_print_their_commands_and_verify_alone_is_checked_by_reading() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        "genesis/a2o/features/devflow/example.feature",
        "@concern:example-concern\nFeature: example\n",
    );
    fx.put(
        "build-manifest.json",
        r#"{"gate":{"projects":{"eprfs":{"dir":"elohim/eprfs"}}}}"#,
    );
    fx.put(
        FILE,
        &file(
            1,
            "- **A** — a\n\n  Checks: concern:example-concern, gate:eprfs, gate:nothing\n\n- **B** — b\n\n  Verify: read it.\n\n",
        ),
    );
    fx.commit("v1");
    let declared = fx.declared();
    let a = declared
        .find(&address("A"))
        .unwrap()
        .declaration
        .clone()
        .unwrap();
    let commands: Vec<_> = a
        .checks
        .iter()
        .map(|c| (c.id.clone(), c.command.clone(), c.reading))
        .collect();
    assert_eq!(
        commands,
        vec![
            (
                "concern:example-concern".into(),
                Some("just test mesh genesis/a2o/features/devflow/example.feature".into()),
                None
            ),
            ("gate:eprfs".into(), Some("just gate eprfs".into()), None),
            ("gate:nothing".into(), None, Some("unknown check")),
        ]
    );
    let b = declared
        .find(&address("B"))
        .unwrap()
        .declaration
        .clone()
        .unwrap();
    assert_eq!(b.checked, Some("checked by reading only"));
    let text = fx.text(ATOM);
    assert!(text.contains("check gate:eprfs: just gate eprfs"), "{text}");
    assert!(text.contains("checked by reading only"), "{text}");
}

/// `fulfill` ticks every reference line of the station in its checkout, two in one plan
/// included, and no other kind.
#[test]
fn fulfil_ticks_every_reference_line_and_no_other_kind() {
    let second = "genesis/docs/superpowers/plans/second.md";
    let fx = Fixture::new(&plan(&[&line("A", "a"), &line("Z", "z"), &line("A", "a")]));
    fx.put(second, &plan(&[&line("A", "a")]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.claim(&address("A"));
    let out = fx.fulfil(&address("A"));
    let ticked = out["ticked"].as_str().unwrap_or_default().to_string();
    assert!(ticked.contains(PLAN) && ticked.contains(second), "{out}");
    let text = std::fs::read_to_string(fx.root.join(PLAN)).unwrap();
    assert_eq!(
        text.matches("- [x] **A** — a").count(),
        2,
        "both references in one plan: {text}"
    );
    assert!(!text.contains("- [ ] **A**"), "{text}");
    assert!(
        text.contains("- [ ] **Z** — z"),
        "a proposal is never ticked"
    );
    assert!(std::fs::read_to_string(fx.root.join(second))
        .unwrap()
        .contains("- [x] **A**"));
    assert!(!std::fs::read_to_string(fx.root.join(FILE))
        .unwrap()
        .contains("[x]"));
}

/// The arrival line's pointer names the station's line in its stations file.
#[test]
fn arrival_points_at_the_stations_line_in_its_file() {
    let fx = Fixture::new(&plan(&[&line("A", "a")]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    let pass = flow::arrival::pass(&fx.root, 0);
    let next = pass.unclaimed.next.expect("A is next");
    assert_eq!(
        (next.address.as_str(), next.path.as_str(), next.line),
        ("alpha/A", FILE, 7)
    );
}

/// `station add` creates a file at version 1, then raises it by one per run, and refuses a name
/// the file already declares.
#[test]
fn station_add_creates_then_raises_the_version_and_refuses_a_declared_name() {
    let fx = Fixture::new(&plan(&[]));
    let first = fx.ok(&[
        "flow", "station", "add", "alpha/A", "--title", "a", "--json",
    ]);
    assert_eq!(
        (first["created"].as_bool(), first["version"].as_u64()),
        (Some(true), Some(1))
    );
    let second = fx.ok(&[
        "flow",
        "station",
        "add",
        "alpha/B",
        "--title",
        "b",
        "--requires",
        "gpu",
        "--verify",
        "it holds.",
        "--json",
    ]);
    assert_eq!(second["version"], 2);
    let text = std::fs::read_to_string(fx.root.join(FILE)).unwrap();
    assert!(
        text.contains("- **B** — b @requires:gpu\n\n  Verify: it holds."),
        "{text}"
    );
    let refused = fx.refused(&["flow", "station", "add", "alpha/A", "--title", "again"]);
    assert!(refused.contains("already declares `A`"), "{refused}");
}

/// `adopt` refuses a habit whole: two plan lines with one name, or a held plan's station with
/// no requirement, and writes nothing for it.
#[test]
fn adopt_refuses_a_habit_whole_and_writes_nothing_for_it() {
    let fx = Fixture::new(&plan(&[&line("A", "a"), &line("A", "a again")]));
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(json["habits"][0]["refused"][0]
        .as_str()
        .unwrap()
        .contains("two plan lines declare `alpha/A`"));
    assert!(!fx.root.join(FILE).exists());

    let fx = Fixture::new(&plan(&[]));
    fx.put(HELD_PLAN, &plan(&[&line("H", "held")]));
    fx.put(PLAN, &plan(&[&line("B", "b")]));
    fx.commit("held");
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("held plan"), "{text}");
    assert!(!fx.root.join(FILE).exists());
}

/// `adopt` refuses a name the file already declares with different words, and leaves one with the
/// same words as it is. The comparison sets aside exactly what §8 names (V1, D-adopt-label): the
/// `(serves …)` suffix, each line's leading whitespace, the trailing tags taken from the plan's
/// frontmatter, and the pair of `**` around the name and where it closes; any other emphasis,
/// trailing whitespace and empty lines are words.
#[test]
fn adopt_compares_words_with_only_what_section_8_sets_aside() {
    let fx = Fixture::new(&plan(&[
        "- [ ] **A — the first station** (serves alpha)",
        &line("B", "b"),
        &line("C", "the same words"),
    ]));
    fx.put(
        FILE,
        &file(
            1,
            &format!(
                "{}{}{}",
                station("A", "the first station"),
                station("B", "different"),
                station("C", "the same words")
            ),
        ),
    );
    fx.commit("hand-made file");
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    let refused: Vec<&str> = json["habits"][0]["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap())
        .collect();
    assert_eq!(refused.len(), 1, "{json}");
    assert!(refused[0].contains("`B` with different words"), "{json}");
    // Set aside: the suffix, leading whitespace, the trailing tags adopt added, and the name's
    // bold pair, wherever it closes.
    for (plan_words, file_words, set_aside) in [
        (
            "**A** — t (serves alpha)\n\n    Verify: it holds.",
            "**A** — t\n\n  Verify: it holds.",
            vec![],
        ),
        (
            "**A** — t",
            "**A** — t @requires:gpu",
            vec!["gpu".to_string()],
        ),
        ("**A — title**", "**A** — title", vec![]),
        ("**A — a **bold** word**", "**A** — a **bold** word", vec![]),
        (
            "**A — short** and more",
            "**A** — **short** and more",
            vec![],
        ),
        ("A — t", "**A** — t", vec![]),
    ] {
        assert_eq!(
            flow::station_verbs::plan_words(plan_words),
            flow::station_verbs::file_words(file_words, &set_aside),
            "{plan_words:?} and {file_words:?} are the same words"
        );
    }
    // Words: emphasis beyond the name's pair, trailing whitespace, an empty line, a tag the line
    // carried, and a name's bold that never closes.
    for (plan_words, file_words) in [
        ("**A** — a **bold** word", "**A** — a bold word"),
        ("**A — a **bold** word**", "**A** — a bold word"),
        (
            "**A** — t\n\nVerify: keep **this**",
            "**A** — t\n\nVerify: keep this",
        ),
        ("**A** — t  ", "**A** — t"),
        ("**A** — t\nVerify: x", "**A** — t\n\nVerify: x"),
        ("**A** — t", "**A** — t @requires:gpu"),
        ("**A — t", "**A** — t"),
        ("**A — short** and more", "**A** — short and more"),
        ("**A1 — X.** Y", "**A1** — X. Y"),
    ] {
        assert_ne!(
            flow::station_verbs::plan_words(plan_words),
            flow::station_verbs::file_words(file_words, &[]),
            "{plan_words:?} and {file_words:?} are different words"
        );
    }
}

/// D-adopt-label in the written file, the canonical rewriting: `**A — title**` is written
/// `- **A** — title` (its tags kept as its own), `**A — X** Y` is written `- **A** — **X** Y`,
/// the title's own bold kept; and the moved claims seal.
/// A name whose bold never closes cannot be written with the same words, and its habit is refused.
/// A declaring paragraph's continuation lines move into the file's declaring paragraph.
#[test]
fn adopt_writes_the_names_bold_as_the_file_does_and_copies_continuation_lines() {
    let fx = Fixture::new(&plan(&["- [ ] **A — the first station (serves alpha)"]));
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("cannot be written in the file's grammar"),
        "{text}"
    );
    assert!(!fx.root.join(FILE).exists());

    let fx = Fixture::new(&plan(&[
        "- [ ] **A — a **bold** word** (serves alpha)",
        "- [ ] **B — short** and more prose (serves alpha)",
        "- [ ] **D — title** (serves alpha) @requires:x",
        "- [ ] **C** — the third station, whose words (serves alpha)\n  run on to a second line",
    ]));
    let claims: Vec<String> = ["A", "B", "C", "D"]
        .iter()
        .map(|n| commitment(&fx.claim(&address(n))))
        .collect();
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    let written = std::fs::read_to_string(fx.root.join(FILE)).unwrap();
    for expected in [
        "- **A** — a **bold** word\n",
        "- **B** — **short** and more prose\n",
        "- **D** — title @requires:x\n",
        "- **C** — the third station, whose words\n  run on to a second line\n",
    ] {
        assert!(written.contains(expected), "{expected:?} in {written}");
    }
    fx.commit("adopt");
    let sealed = fx.ok(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
        "--json",
    ]);
    let rows = sealed["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4, "{sealed}");
    for claim in &claims {
        let row = rows
            .iter()
            .find(|r| r["commitment"] == claim.as_str())
            .unwrap();
        assert_eq!(row["reading"], "cleared", "{sealed}");
    }
}

/// Every file `adopt` would write is parsed first: a line whose true suffix leaves a title ending
/// in a second `(serves …)` group would not parse in the file, so its habit is refused with the
/// parse error and nothing is written.
#[test]
fn adopt_refuses_a_habit_whose_file_would_not_parse() {
    let fx = Fixture::new(&plan(&["- [ ] **A** — t (serves beta) (serves alpha)"]));
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("would not parse, so nothing was written"),
        "{text}"
    );
    assert!(!fx.root.join(FILE).exists());
}

/// Item 1 of the confirmation review, by the rule §8's author set: the first line's `**` tokens
/// are read left to right, an opener pushed and a closer pairing with the nearest unpaired opener
/// before it; the one that pairs with the opener before the name is its close, and every other
/// token is copied where it stands, an opener that closes on a continuation line included. Item 2:
/// every byte not named is copied, so the spaces between a line's own tags are compared as
/// written.
#[test]
fn adopt_rewriting_pairs_the_titles_own_bold_by_count_and_copies_every_other_byte() {
    use flow::station_verbs::{file_words, plan_words};
    for (plan_line, written) in [
        ("**A — a (**bold**) word**", "**A** — a (**bold**) word"),
        ("**A — a **bold** word**", "**A** — a **bold** word"),
        ("**A — X** Y **Z**", "**A** — **X** Y **Z**"),
        ("**A — a **b** c** d", "**A** — **a **b** c** d"),
        // Confirmation review 3, item 1: a combining mark is not punctuation (CommonMark's
        // Unicode punctuation is categories P and S), so `**` after `é` (e, U+0301) closes.
        ("**A — e\u{301}**x", "**A** — **e\u{301}**x"),
        ("**A — a “**b**” c**", "**A** — a “**b**” c"),
        // Code spans bind before emphasis: a `**` inside one is not a delimiter, and an unmatched
        // backtick run is literal text. The span is copied byte for byte.
        (
            "**G1 — Gate `a/**` as a struct** tail",
            "**G1** — **Gate `a/**` as a struct** tail",
        ),
        ("**A — x ``a ` **`` y** z", "**A** — **x ``a ` **`` y** z"),
        ("**A — `x** y", "**A** — **`x** y"),
        (
            "**G1 — Gate x as a struct** (§5) — **RESOLVED 2026-08-12,\n  and more.**",
            "**G1** — **Gate x as a struct** (§5) — **RESOLVED 2026-08-12,\nand more.**",
        ),
        ("**A — short** and more", "**A** — **short** and more"),
        ("**A — X.** Y", "**A** — **X.** Y"),
        (
            "**A** — t (serves alpha) @requires:x  @requires:y",
            "**A** — t @requires:x  @requires:y",
        ),
        ("**A — t** (serves h)  ", "**A** — t  "),
        // Confirmation review 2, item 1: trailing whitespace is passed over before the tags are
        // read, and more than one space between tags reads as one boundary.
        (
            "**A — t** (serves alpha) @requires:x  ",
            "**A** — t @requires:x  ",
        ),
        (
            "**A — t** (serves alpha) @requires:x  @requires:y ",
            "**A** — t @requires:x  @requires:y ",
        ),
    ] {
        assert_eq!(plan_words(plan_line), written, "{plan_line:?}");
    }
    assert_ne!(
        plan_words("**A** — t (serves alpha) @requires:x  @requires:y"),
        file_words("**A** — t @requires:x @requires:y", &[])
    );
    // Added frontmatter tags sit before the line's trailing whitespace, and are set aside there.
    assert_eq!(
        file_words("**A** — t @requires:gpu  ", &["gpu".to_string()]),
        plan_words("**A** — t (serves h)  ")
    );
}

/// An opener left unpaired on the declaring line closes on its continuation line and is copied
/// where it stands, so the line adopts (the shape of holonic-capacity…pivot.md:384); only a name
/// whose own bold runs past its line is refused, naming the line.
#[test]
fn adopt_copies_an_opener_that_closes_on_the_continuation_line() {
    let fx = Fixture::new(&plan(&[
        "- [x] **G1 — Gate x as a struct** (§5) — **RESOLVED 2026-08-12, (serves alpha)\n  done.**",
    ]));
    let claim = commitment(&fx.claim(&address("G1")));
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    let written = std::fs::read_to_string(fx.root.join(FILE)).unwrap();
    let expected = "- **G1** — **Gate x as a struct** (§5) — **RESOLVED 2026-08-12,\n  done.**\n";
    assert!(written.contains(expected), "{expected:?} in {written:?}");
    fx.commit("adopt");
    let sealed = fx.ok(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
        "--json",
    ]);
    let row = sealed["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["commitment"] == claim.as_str())
        .unwrap();
    assert_eq!(row["reading"], "cleared", "{sealed}");

    let fx = Fixture::new(&plan(&[
        "- [ ] **A — runs on (serves alpha)\n  past its line**",
    ]));
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(&format!("at {PLAN}:9 cannot be written"))
            && text.contains("does not close on its own line"),
        "{text}"
    );
    assert!(!fx.root.join(FILE).exists());
}

/// Trailing whitespace is words (§3; the 2026-12-09 ruling on the wording span): a hard-break line
/// adopts with its two spaces kept after the suffix is removed, and its moved claim seals clean.
#[test]
fn adopt_keeps_a_lines_trailing_whitespace_and_its_claim_reads_fresh() {
    let fx = Fixture::new(&plan(&[
        "- [ ] **A** — first part (serves alpha)  \n  and more",
        "- [ ] **B — t** (serves alpha)  ",
    ]));
    let claims: Vec<String> = ["A", "B"]
        .iter()
        .map(|n| commitment(&fx.claim(&address(n))))
        .collect();
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    let written = std::fs::read_to_string(fx.root.join(FILE)).unwrap();
    for expected in ["- **A** — first part  \n  and more\n", "- **B** — t  \n"] {
        assert!(written.contains(expected), "{expected:?} in {written:?}");
    }
    fx.commit("adopt");
    let sealed = fx.ok(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
        "--json",
    ]);
    for claim in &claims {
        let row = sealed["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["commitment"] == claim.as_str())
            .unwrap();
        assert_eq!(row["reading"], "cleared", "{sealed}");
    }
    for name in ["A", "B"] {
        assert!(!state_of(&fx, ATOM, name).contains("stale"), "{name}");
    }
}

/// Item 6 of the confirmation review: adoption is whole or nothing across files. A plan reached
/// through a symbolic link is refused before the stations file is written.
#[test]
fn adopt_checks_every_file_it_will_touch_before_writing_any() {
    let fx = Fixture::new(&plan(&[]));
    let real = "genesis/real-plan.md";
    fx.put(real, &plan(&[&line("A", "a"), "Verify: it holds."]));
    std::fs::remove_file(fx.root.join(PLAN)).unwrap();
    std::os::unix::fs::symlink(fx.root.join(real), fx.root.join(PLAN)).unwrap();
    fx.commit("a plan behind a link");
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("symbolic link"), "{text}");
    assert!(!fx.root.join(FILE).exists(), "nothing written");
    assert!(std::fs::read_to_string(fx.root.join(real))
        .unwrap()
        .contains("Verify: it holds."));
}

/// The plan's requirement travels with each station as its own tags.
#[test]
fn adopt_writes_the_plans_requirement_as_each_stations_own_tags() {
    let mut text = plan(&[&line("A", "a")]);
    text = text.replacen("status: open\n", "status: open\nrequires_env: [gpu]\n", 1);
    let fx = Fixture::new(&text);
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    let written = std::fs::read_to_string(fx.root.join(FILE)).unwrap();
    assert!(written.contains("- **A** — a @requires:gpu"), "{written}");
    assert!(
        !written.contains("requires_env"),
        "the file's requires_env is not written"
    );
}

/// S1 of `2026-11-10-host-compatibility-foundation-plan.md:116`, copied verbatim with its own
/// habit.
const S1_LINE: &str = "- [x] **S1 — refine the four harvest stations (backlog 2026-10-22, spec rung H5) into `compute/measure-on-a-peer.feature`, `compute/peer-executed-stage.feature` and `compute/ci-runner-stewarded.feature`; the on-target station carries `@requires:owned-substrate`** (serves measure-runs-on-a-peer)";
const S1_HABIT: &str = "measure-runs-on-a-peer";
const S1_TITLE: &str = "refine the four harvest stations (backlog 2026-10-22, spec rung H5) into `compute/measure-on-a-peer.feature`, `compute/peer-executed-stage.feature` and `compute/ci-runner-stewarded.feature`; the on-target station carries `@requires:owned-substrate`";

/// Landing 4, §8 "Adoption changes no station's requirement": the plan grammar reads S1's tag
/// from inside a code span, so `adopt` copies the line's words unchanged and adds the capability as
/// a trailing tag, handled as a tag added from the frontmatter is: set aside in the same-words test,
/// cleared by the seal, and listed under its own heading. The file's title is the whole sentence
/// after the separator, never the scanner's display title.
#[test]
fn adopt_keeps_a_requirement_the_plan_grammar_reads_inside_a_code_span() {
    // No `Verify:` paragraph: once it has moved, a plan line no longer reads as the same words as
    // the file's station on a second adoption (landing 3's comparison; landing 4a's report).
    let fx = Fixture::new(&plan(&[S1_LINE]));
    fx.put(
        &format!(".epr-meta/{S1_HABIT}.habit.md"),
        &habit_atom(S1_HABIT),
    );
    fx.commit("S1's habit");
    let s1 = format!("{S1_HABIT}/S1");
    let before = fx.declared().find(&s1).unwrap().clone();
    assert_eq!(
        before.requires_env,
        ["owned-substrate"],
        "the plan grammar's reading"
    );
    assert!(
        before.title.ends_with("the on-target station carries"),
        "the scanner's display title ends at the mention: {:?}",
        before.title
    );
    let claim = commitment(&fx.claim(&s1));

    let out = fx.epr(&["flow", "station", "adopt", PLAN]);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{text}");
    assert!(
        text.contains("tags read from inside a code span by the plan grammar")
            && text.contains(&format!("`{s1}` ({PLAN}:9): @requires:owned-substrate")),
        "{text}"
    );
    let rel = format!(".epr-meta/{S1_HABIT}.stations.md");
    let written = std::fs::read_to_string(fx.root.join(&rel)).unwrap();
    let expected = format!("- **S1** — {S1_TITLE} @requires:owned-substrate\n");
    assert!(written.contains(&expected), "{expected:?} in {written:?}");
    let parsed = flow::stations_file::parse(S1_HABIT, &written).unwrap();
    let station = parsed.station("S1").unwrap();
    assert_eq!(station.title, S1_TITLE);
    assert_ne!(station.title, before.title);
    assert_eq!(station.requires_env, ["owned-substrate"]);

    fx.commit("adopt");
    let after = fx.declared().find(&s1).unwrap().clone();
    assert_eq!(
        after.requires_env,
        ["owned-substrate"],
        "the requirement is unchanged"
    );
    assert!(after.declaration.is_some());
    let sealed = fx.ok(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
        "--json",
    ]);
    let row = sealed["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["commitment"] == claim.as_str())
        .unwrap();
    assert_eq!(row["reading"], "cleared", "{sealed}");
    assert!(!state(&fx.reading(&format!(".epr-meta/{S1_HABIT}.habit.md")), &s1).contains("stale"));
    // Adopted again, the name is left as declared: the added tag is set aside as words.
    let again = fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    let habit = again["habits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["habit"] == S1_HABIT)
        .unwrap();
    assert_eq!(habit["refused"].as_array().unwrap().len(), 0, "{again}");
}

/// A code-span mention the line also carries as a trailing tag adds nothing; a line with a tag of
/// its own in a code span takes no tag from its plan's frontmatter, because the plan grammar
/// resolves its requirement from the line (§8). A tag in the middle of the line, outside a code
/// span, is something the file cannot hold: the habit is refused, naming the line.
#[test]
fn adopt_adds_a_code_span_tag_once_and_refuses_a_tag_in_the_middle_of_the_line() {
    let mut text = plan(&[
        "- [ ] **A** — names `@requires:x` (serves alpha) @requires:x",
        "- [ ] **B** — names `@requires:y` and `@requires:y` (serves alpha)",
    ]);
    text = text.replacen("status: open\n", "status: open\nrequires_env: [gpu]\n", 1);
    let fx = Fixture::new(&text);
    let out = fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    let written = std::fs::read_to_string(fx.root.join(FILE)).unwrap();
    for expected in [
        "- **A** — names `@requires:x` @requires:x\n",
        "- **B** — names `@requires:y` and `@requires:y` @requires:y\n",
    ] {
        assert!(written.contains(expected), "{expected:?} in {written:?}");
    }
    assert!(!written.contains("gpu"), "{written}");
    assert_eq!(
        out["habits"][0]["from_code_spans"],
        serde_json::json!([format!("`alpha/B` ({PLAN}:12): @requires:y")]),
        "{out}"
    );

    let fx = Fixture::new(&plan(&["- [ ] **A** — t @requires:x more (serves alpha)"]));
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(&format!(
            "`alpha/A` at {PLAN}:9 has a `@requires:` tag in the middle of the line"
        )),
        "{text}"
    );
    assert!(!fx.root.join(FILE).exists());
}

/// Landing 4, §8 "Which `**` closes the name": a token is a run of exactly two `*` outside a code
/// span; a run of any other length is not a token and is copied.
#[test]
fn adopt_reads_only_runs_of_exactly_two_stars_as_tokens() {
    use flow::station_verbs::plan_words;
    for (plan_line, written) in [
        ("**A — x ***y*** z** w", "**A** — **x ***y*** z** w"),
        // A lone star that can only open (native-delivery-sprint-plan.md:346's shape) or only
        // close (:417's) between the name's opener and its close: the close is the final `**`.
        (
            "**D3 — scripts/ci .epr-meta inject: a long *_SECS default names the habit that prices it** — 66994b31d",
            "**D3** — **scripts/ci .epr-meta inject: a long *_SECS default names the habit that prices it** — 66994b31d",
        ),
        (
            "**E4 — delivery-stasis pain-sweep station merges origin pain/* branches into dev locally** — 3d91ec75c",
            "**E4** — **delivery-stasis pain-sweep station merges origin pain/* branches into dev locally** — 3d91ec75c",
        ),
        // :274's shape: a star that can both open and close.
        (
            "**B3 — orchestrator derives the run class and sends RUN_CLASS to every downstream; [run:*] commit tag** — 58b6b5456 1d29b1128",
            "**B3** — **orchestrator derives the run class and sends RUN_CLASS to every downstream; [run:*] commit tag** — 58b6b5456 1d29b1128",
        ),
    ] {
        assert_eq!(plan_words(plan_line), written, "{plan_line:?}");
    }
    // `***` after the title is no token, so the name's bold has no partner on its line.
    let fx = Fixture::new(&plan(&["- [ ] **A — x*** (serves alpha)"]));
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("does not close on its own line"), "{text}");
    assert!(!fx.root.join(FILE).exists());
}

/// Landing 4, item 2: every reader of a stations file's requirements takes them from the parsed
/// tags and the parsed `requires_env:`, never from a search of the text. A mention in a code span
/// requires nothing in the declaration, the scope reconciler, the placement budget or the arrival
/// line; a frontmatter key the parser does not read (`requires-env`) requires nothing either.
#[test]
fn readers_take_a_stations_requirement_from_its_parsed_tags_and_never_a_mention() {
    let fx = Fixture::new(&plan(&[&line("A", "a"), &line("B", "b")]));
    fx.put(
        "genesis/manifests/cluster-state.yaml",
        "updated: 2026-12-11\nresources:\n  household-nodes:\n    role: the household mesh\n    available: true\n    provides_node_types: [household]\n  absent-cap:\n    role: down\n    available: false\n    provides_node_types: [remote]\n",
    );
    fx.put(
        FILE,
        &format!(
            "---\nepr-stations-version: 1\nhabit: {HABIT}\nversion: 1\nrequires-env: [absent-cap]\n---\n\n{}{}",
            station("A", "names `@requires:absent-cap` in a code span"),
            station("B", "b @requires:absent-cap")
        ),
    );
    fx.commit("declare A and B");
    let declared = fx.declared();
    assert!(declared
        .find(&address("A"))
        .unwrap()
        .requires_env
        .is_empty());
    assert_eq!(
        declared.find(&address("B")).unwrap().requires_env,
        ["absent-cap"]
    );
    let scope = flow::scope::scope_report(&fx.root, None).unwrap();
    assert!(
        !scope.to_held.iter().any(|m| m.src == PLAN || m.src == FILE),
        "A requires nothing, so the plan is mixed"
    );
    let report = flow::placement::placement(&fx.root, None).unwrap();
    let row = report
        .gaps
        .per_doc
        .iter()
        .find(|r| r.doc == FILE)
        .cloned()
        .unwrap();
    assert_eq!((row.open, row.blocked), (1, 1), "{row:?}");
    let pass = flow::arrival::pass(&fx.root, 0);
    assert_eq!(
        pass.unclaimed.next.expect("A is next").address,
        address("A")
    );
    assert_eq!(pass.unclaimed.excluded, 1, "B alone is off the plate");
}

/// Review of landing 4a, finding 1: `flow context` on a stations file reads it by its own parser
/// only. A frontmatter key §3 ignores (`requires-env`) blocks nothing, a station's requirement is
/// its parsed tags else its parsed `requires_env:`, and a code-span mention such as
/// `@requires:…` is never handed to the plan decomposition (finding 2: that used to panic).
#[test]
fn context_reads_a_stations_file_by_its_own_parser_only() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        "genesis/manifests/cluster-state.yaml",
        "updated: 2026-12-11\nresources:\n  household-nodes:\n    role: the household mesh\n    available: true\n    provides_node_types: [household]\n  absent-cap:\n    role: down\n    available: false\n    provides_node_types: [remote]\n",
    );
    fx.put(
        FILE,
        &format!(
            "---\nepr-stations-version: 1\nhabit: {HABIT}\nversion: 1\nrequires-env: [absent-cap]\n---\n\n## Acceptance\n\n{}{}",
            station("A", "explain the `@requires:…` notation"),
            station("B", "b @requires:absent-cap")
        ),
    );
    fx.commit("declare A and B");
    let json = fx.json(FILE);
    let queue = &json["actionable"];
    let blocked_by_cap = |item: &Value| {
        item["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b.as_str().unwrap().contains("absent-cap"))
    };
    let items: Vec<&Value> = queue["ranked"]
        .as_array()
        .unwrap()
        .iter()
        .chain(queue["blocked"].as_array().unwrap())
        .collect();
    let line = |n: u64| {
        items
            .iter()
            .find(|i| i["authored_line"] == n)
            .copied()
            .unwrap_or_else(|| panic!("no item at line {n}: {queue}"))
    };
    assert!(!blocked_by_cap(line(10)), "A requires nothing: {queue}");
    assert!(blocked_by_cap(line(12)), "B requires absent-cap: {queue}");
}

/// The scope reconciler's walk passes over a stations file that sits inside one of its trees: it is
/// no document of the plate, and `hold --scope` never moves it (§8).
#[test]
fn scope_never_reads_a_stations_file_as_a_document() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        "genesis/manifests/cluster-state.yaml",
        "updated: 2026-12-11\nresources:\n  household-nodes:\n    role: the household mesh\n    available: true\n    provides_node_types: [household]\n  absent-cap:\n    role: down\n    available: false\n    provides_node_types: [remote]\n",
    );
    let dir = "genesis/docs/superpowers/plans/.epr-meta";
    fx.put(&format!("{dir}/gamma.habit.md"), &habit_atom("gamma"));
    let stations = format!("{dir}/gamma.stations.md");
    fx.put(
        &stations,
        "---\nepr-stations-version: 1\nhabit: gamma\nversion: 1\nrequires_env: [absent-cap]\n---\n\n- **A** — names `@requires:absent-cap` @requires:absent-cap\n",
    );
    fx.commit("a stations file inside a scope tree");
    let scope = flow::scope::scope_report(&fx.root, None).unwrap();
    assert!(
        !scope.to_held.iter().any(|m| m.src == stations),
        "{:?}",
        scope.to_held.iter().map(|m| &m.src).collect::<Vec<_>>()
    );
}

/// `--seal` refuses while the file differs from HEAD, and leaves a claim stale that was stale
/// before the adoption (V2).
#[test]
fn seal_refuses_an_uncommitted_file_and_clears_only_what_the_adoption_moved() {
    let fx = Fixture::new(&plan(&[&line("A", "a"), &line("B", "b")]));
    fx.claim(&address("A"));
    fx.claim(&address("B"));
    // B's words change before the adoption: its claim is stale on its own account.
    fx.put(PLAN, &plan(&[&line("A", "a"), &line("B", "b, reworded")]));
    fx.commit("reword B");
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    let refused = fx.refused(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
    ]);
    assert!(refused.contains("differs from HEAD"), "{refused}");
    fx.commit("adopt");
    let sealed = fx.ok(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
        "--json",
    ]);
    let rows = sealed["rows"].as_array().unwrap();
    let reading = |name: &str| {
        rows.iter()
            .find(|r| r["station"] == address(name))
            .map(|r| r["reading"].as_str().unwrap().to_string())
            .unwrap()
    };
    assert_eq!(reading("A"), "cleared");
    assert!(reading("B").starts_with("left stale"), "{sealed}");
}

/// `--seal` refuses a file that differs from HEAD whatever it would seal: here the edit leaves the
/// file unparseable, so no plan line reads as a reference, and the seal is still refused.
#[test]
fn seal_refuses_a_dirty_file_that_no_longer_parses() {
    let fx = Fixture::new(&plan(&[&line("A", "a")]));
    fx.claim(&address("A"));
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    fx.commit("adopt");
    fx.put(FILE, "---\nhabit: alpha\n---\nbroken\n");
    let before = fx.ledger_bytes();
    let refused = fx.refused(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
    ]);
    assert!(refused.contains("differs from HEAD"), "{refused}");
    assert_eq!(fx.ledger_bytes(), before, "nothing written");
}

/// `--seal` compares the words the adoption moved with the committed declaration: a station whose
/// words were changed in the file before the commit is left stale, and nothing is written for it.
#[test]
fn seal_leaves_stale_a_station_whose_words_changed_before_the_commit() {
    let fx = Fixture::new(&plan(&[&line("A", "a")]));
    fx.claim(&address("A"));
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    fx.put(FILE, &file(1, &station("A", "a, and more")));
    fx.commit("adopt, then reword");
    let before = fx.ledger_bytes();
    let sealed = fx.ok(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
        "--json",
    ]);
    let reading = sealed["rows"][0]["reading"].as_str().unwrap();
    assert!(
        reading.starts_with("left stale"),
        "the claim's sealed words were the plan's, not the file's now: {sealed}"
    );
    assert_eq!(
        fx.ledger_bytes(),
        before,
        "no ruling clears a changed promise"
    );
    assert!(state_of(&fx, PLAN, "A").contains("stale"));
}

/// `--seal` lists an accepted commitment and writes nothing for it, for a session other than the
/// adopting one to clear.
#[test]
fn seal_lists_an_accepted_commitment_and_writes_nothing() {
    let fx = Fixture::new(&plan(&[&line("A", "a")]));
    let accepted = fx.accept("A");
    assert_eq!(state_of(&fx, PLAN, "A"), "accepted");
    fx.commit("accepted");
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    fx.commit("adopt");
    let before = fx.ledger_bytes();
    let sealed = fx.ok(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
        "--json",
    ]);
    let row = &sealed["rows"][0];
    assert_eq!(row["commitment"], accepted.as_str());
    assert!(
        row["reading"]
            .as_str()
            .unwrap()
            .starts_with("accepted; nothing written"),
        "{sealed}"
    );
    assert!(row.get("note").is_none());
    assert_eq!(fx.ledger_bytes(), before, "the ledger is unchanged");
}

/// The projector stages one spec per committed revision of a stations file that parses, and
/// none for a tree with no file.
#[test]
fn the_projector_stages_a_spec_for_every_parsing_revision() {
    let fx = Fixture::new(&plan(&[]));
    let specs = |fx: &Fixture| {
        fx.records()
            .iter()
            .filter(|(_, r)| matches!(r, FlowRecord::Spec(s) if s.id == "habit:alpha"))
            .count()
    };
    fx.ok(&["flow", "project", "--any-commit", "--json"]);
    assert_eq!(specs(&fx), 0);
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.put(FILE, "---\nhabit: alpha\n---\nbroken\n");
    fx.commit("broken");
    fx.put(
        FILE,
        &file(2, &format!("{}{}", station("A", "a"), station("B", "b"))),
    );
    fx.commit("v2");
    fx.ok(&["flow", "project", "--any-commit", "--json"]);
    assert_eq!(
        specs(&fx),
        2,
        "v1 and v2; the broken revision is passed over"
    );
}

/// The scope reconciler reads a reference line by its station's requirement (its own tags, else
/// its file's `requires_env:`), never the plan's: a plan that requires a capability that is down
/// stays on the plate when its one line refers to a station that requires nothing.
#[test]
fn scope_reads_a_reference_line_by_its_stations_requirement() {
    let mut text = plan(&[&line("A", "a")]);
    text = text.replacen(
        "status: open\n",
        "status: open\nrequires_env: [absent-cap]\n",
        1,
    );
    let fx = Fixture::new(&text);
    fx.put(
        "genesis/manifests/cluster-state.yaml",
        "updated: 2026-12-11\nresources:\n  household-nodes:\n    role: the household mesh\n    available: true\n    provides_node_types: [household]\n  absent-cap:\n    role: down\n    available: false\n    provides_node_types: [remote]\n",
    );
    fx.commit("cluster state");
    let held = |fx: &Fixture| {
        flow::scope::scope_report(&fx.root, None)
            .unwrap()
            .to_held
            .iter()
            .any(|m| m.src == PLAN)
    };
    assert!(
        held(&fx),
        "before the file, the plan's requirement holds it"
    );
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("declare A");
    assert!(
        !held(&fx),
        "the reference reads A's requirement, which is none"
    );
}

// ── Review round 1 regressions ─────────────────────────────────────────────────────────────

/// H3: in a clone cut short, only a station born at the shallow boundary reads `unresolved`. One
/// born later, in a habit's file created after the boundary, reads its lineage as usual: here X,
/// moved from `alpha/P` into a new `beta` file, continues it.
#[test]
fn lineage_in_a_cut_short_clone_reads_a_later_birth_as_usual() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("P", "p"), station("Q", "q"))),
    );
    fx.commit("v1");
    fx.put(FILE, &file(2, &station("Q", "q")));
    fx.put(
        ".epr-meta/beta.stations.md",
        "---\nepr-stations-version: 1\nhabit: beta\nversion: 1\n---\n\n- **X** — p\n\n  Was: alpha/P\n",
    );
    fx.commit("move P to beta as X");
    let shallow = fx.temporary.path().join("shallow");
    let url = format!("file://{}", fx.root.display());
    git(
        fx.temporary.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "2",
            &url,
            shallow.to_str().unwrap(),
        ],
    );
    assert_eq!(
        git(&shallow, &["rev-parse", "--is-shallow-repository"]),
        "true"
    );
    let declared = stations::declared(&shallow);
    let x = declared.find(&format!("{OTHER}/X")).unwrap();
    let lineage = &x.declaration.as_ref().unwrap().lineage;
    assert_eq!(lineage.len(), 1, "{lineage:?}");
    assert_eq!(lineage[0].relation.label(), "formerly", "{lineage:?}");
    assert_eq!(lineage[0].station, address("P"));
    // Q was born at the boundary, and names nothing: no lineage to resolve.
    let q = declared.find(&address("Q")).unwrap();
    assert!(q.declaration.as_ref().unwrap().lineage.is_empty());
}

/// §7 "Continuing carries state", in the verbs: a claim made under A, renamed A1, is the claim a
/// fulfil of `alpha/A1` takes, and a second claim on A1 is refused naming it until it supersedes.
#[test]
fn a_claim_carried_from_an_old_name_is_the_one_the_new_address_resolves() {
    let fx = Fixture::new(&plan(&[&line("A1", "a")]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    let claim = fx.claim(&address("A"));
    fx.put(FILE, &file(2, &station_was("A1", "a", "A")));
    fx.commit("v2: rename");
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let refused = fx.refused(&[
        "flow",
        "claim",
        "--on",
        &address("A1"),
        "--session",
        REVIEW_SESSION,
    ]);
    assert!(refused.contains("already claimed"), "{refused}");
    assert!(refused.contains("--supersede"), "{refused}");
    let out = fx.fulfil(&address("A1"));
    assert!(
        out.to_string().contains(&commitment(&claim)),
        "the fulfil discharges the carried claim: {out}"
    );
    assert!(
        out["ticked"].as_str().unwrap_or_default().contains(PLAN),
        "the box of the station that continues it is ticked: {out}"
    );
    assert!(state_of(&fx, PLAN, "A1").starts_with("fulfilled"));
    // Taken over by address: the supersede names the carried claim.
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    let claim = fx.claim(&address("A"));
    fx.put(FILE, &file(2, &station_was("A1", "a", "A")));
    fx.commit("v2: rename");
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let taken = fx.ok(&[
        "flow",
        "claim",
        "--on",
        &address("A1"),
        "--session",
        REVIEW_SESSION,
        "--supersede",
        "--json",
    ]);
    assert!(
        taken.to_string().contains(&commitment(&claim)),
        "it names what it superseded: {taken}"
    );
}

/// The scope reconciler holds a plan with no requirement of its own whose only line refers to a
/// station requiring a capability that is down: the reference's requirement is scope information.
#[test]
fn scope_holds_a_tagless_plan_whose_only_reference_requires_a_down_capability() {
    let fx = Fixture::new(&plan(&[&line("A", "a")]));
    fx.put(
        "genesis/manifests/cluster-state.yaml",
        "updated: 2026-12-11\nresources:\n  household-nodes:\n    role: the household mesh\n    available: true\n    provides_node_types: [household]\n  absent-cap:\n    role: down\n    available: false\n    provides_node_types: [remote]\n",
    );
    fx.commit("cluster state");
    let held = |fx: &Fixture| {
        flow::scope::scope_report(&fx.root, None)
            .unwrap()
            .to_held
            .iter()
            .any(|m| m.src == PLAN)
    };
    assert!(!held(&fx), "a plan saying nothing about scope stays put");
    fx.put(FILE, &file(1, &station("A", "a @requires:absent-cap")));
    fx.commit("declare A, requiring absent-cap");
    assert!(
        held(&fx),
        "its reference reads A's requirement, which is down"
    );
}

/// `station add` writes only inside its checkout: a stations file that is a symbolic link is
/// refused, and the link's target is unchanged.
#[test]
fn station_add_refuses_to_write_through_a_symlink() {
    let fx = Fixture::new(&plan(&[]));
    let outside = fx.temporary.path().join("outside.md");
    let text = file(1, &station("A", "a"));
    std::fs::write(&outside, &text).unwrap();
    std::os::unix::fs::symlink(&outside, fx.root.join(FILE)).unwrap();
    let refused = fx.refused(&["flow", "station", "add", "alpha/B", "--title", "b"]);
    assert!(refused.contains("symbolic link"), "{refused}");
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), text);
}

/// A file at the highest version a `u32` holds takes no station: a deliberate refusal, never an
/// overflow.
#[test]
fn station_add_refuses_a_file_at_the_highest_version() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(u32::MAX, &station("A", "a")));
    let refused = fx.refused(&["flow", "station", "add", "alpha/B", "--title", "b"]);
    assert!(
        refused.contains("highest a stations file can hold"),
        "{refused}"
    );
    assert!(!std::fs::read_to_string(fx.root.join(FILE))
        .unwrap()
        .contains("**B**"));
}

/// The first slice's rule, enforced: the session that reworded a station whose commitment was
/// accepted does not clear it; another registered session does. A rewording commit that names no
/// session leaves the seat unmeasured, and the accepted commitment is not cleared.
#[test]
fn the_session_that_reworded_an_accepted_station_does_not_clear_it() {
    let digest_of = |fx: &Fixture| fx.declared().find(&address("A")).unwrap().wording.clone();
    let ruling = |fx: &Fixture, on: &str, digest: &str, session: &str| {
        fx.epr(&[
            "flow",
            "note",
            "--on",
            on,
            "--kind",
            "ruling",
            "--reason",
            "checked against the new words",
            "--wording",
            digest,
            "--session",
            session,
            "--json",
        ])
    };
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    let accepted = fx.accept("A");
    fx.commit("accepted");
    fx.put(FILE, &file(2, &station("A", "a, reworded")));
    git(&fx.root, &["add", "-A"]);
    git(
        &fx.root,
        &[
            "commit",
            "-qm",
            &format!("reword A\n\nClaude-Session: {SESSION}"),
        ],
    );
    let digest = digest_of(&fx);
    assert!(state_of(&fx, ATOM, "A").contains("stale"));
    let out = ruling(&fx, &accepted, &digest, SESSION);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("the session that reworded station"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(state_of(&fx, ATOM, "A").contains("stale"));
    let out = ruling(&fx, &accepted, &digest, REVIEW_SESSION);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(state_of(&fx, ATOM, "A"), "accepted");

    // Item 4 of the confirmation review: the rewording is the commit that changed THIS station's
    // wording span. Session S rewords accepted A, then session T edits only B: S is still refused,
    // and T, who changed nothing of A, is not.
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("A", "a"), station("B", "b"))),
    );
    fx.commit("v1");
    let accepted = fx.accept("A");
    fx.commit("accepted");
    fx.put(
        FILE,
        &file(
            2,
            &format!("{}{}", station("A", "a, reworded"), station("B", "b")),
        ),
    );
    git(&fx.root, &["add", "-A"]);
    git(
        &fx.root,
        &[
            "commit",
            "-qm",
            &format!("reword A\n\nClaude-Session: {SESSION}"),
        ],
    );
    fx.put(
        FILE,
        &file(
            3,
            &format!(
                "{}{}",
                station("A", "a, reworded"),
                station("B", "b, edited")
            ),
        ),
    );
    git(&fx.root, &["add", "-A"]);
    git(
        &fx.root,
        &[
            "commit",
            "-qm",
            &format!("edit B\n\nClaude-Session: {REVIEW_SESSION}"),
        ],
    );
    let digest = digest_of(&fx);
    let out = ruling(&fx, &accepted, &digest, SESSION);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("the session that reworded station"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = ruling(&fx, &accepted, &digest, REVIEW_SESSION);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(state_of(&fx, ATOM, "A"), "accepted");

    // A rewording commit that names no session: unmeasured, so not cleared.
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    let accepted = fx.accept("A");
    fx.commit("accepted");
    fx.put(FILE, &file(2, &station("A", "a, reworded")));
    fx.commit("reword A, unattributed");
    let digest = digest_of(&fx);
    let out = ruling(&fx, &accepted, &digest, REVIEW_SESSION);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("unmeasured"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Confirmation review 2, items 4 and 5: the rewording search follows the station through a
/// rename in its file, and a parent revision it cannot read is missing evidence, never a change.
#[test]
fn the_rewording_search_follows_a_rename_and_stops_unmeasured_at_a_cut_short_history() {
    let ruling = |fx: &Fixture, on: &str, digest: &str, session: &str| {
        fx.epr(&[
            "flow",
            "note",
            "--on",
            on,
            "--kind",
            "ruling",
            "--reason",
            "checked",
            "--wording",
            digest,
            "--session",
            session,
            "--json",
        ])
    };
    let attributed = |fx: &Fixture, message: &str, session: &str| {
        git(&fx.root, &["add", "-A"]);
        git(
            &fx.root,
            &[
                "commit",
                "-qm",
                &format!("{message}\n\nClaude-Session: {session}"),
            ],
        );
        git(&fx.root, &["rev-parse", "HEAD"])
    };
    // T renames accepted A to B, then S rewords B: S is refused, T is not.
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    let accepted = fx.accept("A");
    fx.commit("accepted");
    fx.put(FILE, &file(2, &station_was("B", "a", "A")));
    attributed(&fx, "rename A to B", REVIEW_SESSION);
    fx.put(FILE, &file(3, &station_was("B", "a, reworded", "A")));
    attributed(&fx, "reword B", SESSION);
    let digest = fx.declared().find(&address("B")).unwrap().wording.clone();
    let out = ruling(&fx, &accepted, &digest, SESSION);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("the session that reworded station"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = ruling(&fx, &accepted, &digest, REVIEW_SESSION);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // S rewords A before the boundary of a cut-short history whose boundary commit, T's, only
    // edits B: the seat is unmeasured, so neither clears.
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("A", "a"), station("B", "b"))),
    );
    fx.commit("v1");
    let accepted = fx.accept("A");
    fx.commit("accepted");
    fx.put(
        FILE,
        &file(
            2,
            &format!("{}{}", station("A", "a, reworded"), station("B", "b")),
        ),
    );
    attributed(&fx, "reword A", SESSION);
    fx.put(
        FILE,
        &file(
            3,
            &format!(
                "{}{}",
                station("A", "a, reworded"),
                station("B", "b, edited")
            ),
        ),
    );
    let boundary = attributed(&fx, "edit B", REVIEW_SESSION);
    std::fs::write(fx.root.join(".git/shallow"), format!("{boundary}\n")).unwrap();
    let digest = fx.declared().find(&address("A")).unwrap().wording.clone();
    for session in [SESSION, REVIEW_SESSION] {
        let out = ruling(&fx, &accepted, &digest, session);
        assert!(!out.status.success(), "{session}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("unmeasured") && stderr.contains("cut short"),
            "{stderr}"
        );
    }

    // Confirmation review 3, item 4: only proven absence counts. S rewords A; T breaks B's
    // syntax, so the file does not parse; U repairs B. The parent of U's commit does not parse,
    // which is missing evidence, never "A changed here": S stays refused, and so does U.
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("A", "a"), station("B", "b"))),
    );
    fx.commit("v1");
    let accepted = fx.accept("A");
    fx.commit("accepted");
    fx.put(
        FILE,
        &file(
            2,
            &format!("{}{}", station("A", "a, reworded"), station("B", "b")),
        ),
    );
    attributed(&fx, "reword A", SESSION);
    fx.put(
        FILE,
        &file(2, &format!("{}- **B** b\n\n", station("A", "a, reworded"))),
    );
    attributed(&fx, "break B", REVIEW_SESSION);
    fx.put(
        FILE,
        &file(
            3,
            &format!("{}{}", station("A", "a, reworded"), station("B", "b")),
        ),
    );
    attributed(&fx, "repair B", ACCEPT_SESSION);
    let digest = fx.declared().find(&address("A")).unwrap().wording.clone();
    for session in [SESSION, ACCEPT_SESSION] {
        let out = ruling(&fx, &accepted, &digest, session);
        assert!(!out.status.success(), "{session}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("unmeasured") && stderr.contains("does not parse"),
            "{stderr}"
        );
    }
}

/// Confirmation review 4, item 3: for a station declared only in a plan, a revision whose
/// frontmatter does not close, or in which the station cannot be placed, is missing evidence and
/// never absence. S rewords accepted A; T breaks the plan (the closing fence removed, or a
/// `serves` naming two habits); U repairs it. S stays refused, and so does U.
#[test]
fn a_plan_revision_that_cannot_place_the_station_is_unmeasured() {
    let ruling = |fx: &Fixture, on: &str, digest: &str, session: &str| {
        fx.epr(&[
            "flow",
            "note",
            "--on",
            on,
            "--kind",
            "ruling",
            "--reason",
            "checked",
            "--wording",
            digest,
            "--session",
            session,
            "--json",
        ])
    };
    let attributed = |fx: &Fixture, message: &str, session: &str| {
        git(&fx.root, &["add", "-A"]);
        git(
            &fx.root,
            &[
                "commit",
                "-qm",
                &format!("{message}\n\nClaude-Session: {session}"),
            ],
        );
    };
    let doc = |head: &str, a: &str| {
        format!("---\nid: switch\nkind: work\nstatus: open\n{head}\n# Switch\n\n- [ ] **A** — {a}\n\n- [ ] **B** — b\n")
    };
    let closed = "serves: alpha\n---\n";
    for (broken, says) in [
        ("serves: alpha\n", "does not close"),
        ("serves:\n  - alpha\n  - beta\n---\n", "cannot be placed"),
    ] {
        let fx = Fixture::new(&doc(closed, "a"));
        let accepted = fx.accept("A");
        fx.commit("accepted");
        fx.put(PLAN, &doc(closed, "a, reworded"));
        attributed(&fx, "reword A", SESSION);
        fx.put(PLAN, &doc(broken, "a, reworded"));
        attributed(&fx, "break the plan", REVIEW_SESSION);
        fx.put(PLAN, &doc(closed, "a, reworded"));
        attributed(&fx, "repair the plan", ACCEPT_SESSION);
        let digest = fx.declared().find(&address("A")).unwrap().wording.clone();
        for session in [SESSION, ACCEPT_SESSION] {
            let out = ruling(&fx, &accepted, &digest, session);
            assert!(!out.status.success(), "{says}: {session}");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.contains("unmeasured") && stderr.contains(says),
                "{stderr}"
            );
        }
    }
}

/// Confirmation review 2, item 3: a qualified habit's address splits at its LAST `/`, so the
/// rewording guard reads `modules/tool#native/Q1` as habit `modules/tool#native`, station `Q1`, on
/// a habit with no stations file: the rewording session is refused and another clears.
#[test]
fn a_qualified_station_clears_through_another_session_after_its_rewording() {
    let fx = Fixture::new(&plan(&[]));
    let source = fx.temporary.path().join("source");
    std::fs::create_dir_all(&source).unwrap();
    git(&source, &["init", "-q"]);
    write(
        &source,
        ".epr-meta/repository.yaml",
        "version: 1\nagent: repo:fixture/tool\n",
    );
    write(&source, ".epr-meta/native.habit.md", &habit_atom("native"));
    git(&source, &["add", ".epr-meta"]);
    git(
        &source,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.test",
            "commit",
            "-qm",
            "owner",
        ],
    );
    git(
        &fx.root,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            source.to_str().unwrap(),
            "modules/tool",
        ],
    );
    fx.put(
        PLAN,
        &plan(&["- [ ] **Q1** — qualified (serves modules/tool#native)"]),
    );
    fx.commit("a qualified station");
    let q1 = "modules/tool#native/Q1";
    let accepted = fx.accept_at(q1);
    fx.commit("accepted");
    fx.put(
        PLAN,
        &plan(&["- [x] **Q1** — qualified, reworded (serves modules/tool#native)"]),
    );
    git(&fx.root, &["add", "-A"]);
    git(
        &fx.root,
        &[
            "commit",
            "-qm",
            &format!("reword Q1\n\nClaude-Session: {SESSION}"),
        ],
    );
    let digest = fx.declared().find(q1).unwrap().wording.clone();
    let ruling = |session: &str| {
        fx.epr(&[
            "flow",
            "note",
            "--on",
            &accepted,
            "--kind",
            "ruling",
            "--reason",
            "checked",
            "--wording",
            &digest,
            "--session",
            session,
            "--json",
        ])
    };
    let out = ruling(SESSION);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("the session that reworded station"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = ruling(REVIEW_SESSION);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Confirmation review 2, item 6: adoption is atomic against an I/O failure. Every file is written
/// to a temporary sibling before any is put in place, so a plan whose temporary cannot be created
/// leaves no stations file, no temporary, and the plan unchanged. The failure is a name too long
/// for the filesystem once the temporary's suffix is added: it fails the same way when the tests
/// run as root, which permission bits do not stop.
#[test]
fn adopt_writes_nothing_when_one_file_cannot_be_written() {
    let fx = Fixture::new(&plan(&[]));
    let long = format!("genesis/docs/superpowers/plans/{}.md", "p".repeat(230));
    fx.put(&long, &plan(&[&line("A", "a"), "Verify: it holds."]));
    fx.commit("a plan with a long name");
    let before = std::fs::read_to_string(fx.root.join(&long)).unwrap();
    let out = fx.epr(&["flow", "station", "adopt", &long, "--json"]);
    assert!(!out.status.success());
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("so nothing was written"), "{text}");
    assert!(!fx.root.join(FILE).exists());
    let leftovers: Vec<String> = [".epr-meta", "genesis/docs/superpowers/plans"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(fx.root.join(dir)).unwrap())
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".epr-adopt-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    assert_eq!(
        std::fs::read_to_string(fx.root.join(&long)).unwrap(),
        before
    );
}

/// Confirmation review 3, item 2: adopt's temporary files are created exclusively under names no
/// other run predicts, so a symbolic link pre-placed at the old temporary name is never followed.
#[test]
fn adopt_never_follows_a_link_placed_where_a_temporary_was_once_named() {
    let fx = Fixture::new(&plan(&[&line("A", "a"), "Verify: it holds."]));
    let victim = fx.temporary.path().join("victim");
    std::fs::write(&victim, "untouched").unwrap();
    for old in [
        ".epr-meta/.alpha.stations.md.epr-adopt",
        "genesis/docs/superpowers/plans/.switch.md.epr-adopt",
    ] {
        std::os::unix::fs::symlink(&victim, fx.root.join(old)).unwrap();
    }
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched");
    assert!(std::fs::read_to_string(fx.root.join(FILE))
        .unwrap()
        .contains("- **A** — a\n"));
    let leftovers: Vec<String> = [".epr-meta", "genesis/docs/superpowers/plans"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(fx.root.join(dir)).unwrap())
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".epr-adopt-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

/// Confirmation review 3, item 3: every original is read before anything is written, and a read
/// that fails aborts with nothing written.
#[test]
fn adopt_reads_every_original_before_writing_and_aborts_when_one_cannot_be_read() {
    let fx = Fixture::new(&plan(&[&line("A", "a"), "Verify: it holds."]));
    let before = std::fs::read_to_string(fx.root.join(PLAN)).unwrap();
    // A directory where the stations file goes: it exists and cannot be read as a file.
    std::fs::create_dir_all(fx.root.join(FILE).join("x")).unwrap();
    let out = fx.epr(&["flow", "station", "adopt", PLAN, "--json"]);
    assert!(!out.status.success());
    assert_eq!(std::fs::read_to_string(fx.root.join(PLAN)).unwrap(), before);
    assert!(fx.root.join(FILE).is_dir());
}

/// Tags separated by runs of spaces or tabs are copied as written and the file parses (§3, landing
/// 4: the parser splits on runs of spaces or tabs, as the plan scanners do), so each moved claim
/// reads fresh.
#[test]
fn adopt_copies_tags_apart_by_spaces_or_tabs_as_written() {
    let lines = [
        (
            "A",
            "- [ ] **A** — t (serves alpha) @requires:x  @requires:y",
            "- **A** — t @requires:x  @requires:y\n",
        ),
        (
            "B",
            "- [ ] **B** — t (serves alpha) @requires:x\t@requires:y",
            "- **B** — t @requires:x\t@requires:y\n",
        ),
        (
            "C",
            "- [ ] **C** — t (serves alpha)\t@requires:x @requires:y",
            "- **C** — t\t@requires:x @requires:y\n",
        ),
    ];
    let fx = Fixture::new(&plan(&lines.map(|(_, line, _)| line)));
    let claims: Vec<String> = lines
        .iter()
        .map(|(name, _, _)| commitment(&fx.claim(&address(name))))
        .collect();
    fx.ok(&["flow", "station", "adopt", PLAN, "--json"]);
    let written = std::fs::read_to_string(fx.root.join(FILE)).unwrap();
    for (_, _, expected) in lines {
        assert!(written.contains(expected), "{expected:?} in {written:?}");
    }
    for (name, _, _) in lines {
        assert_eq!(
            fx.declared().find(&address(name)).unwrap().requires_env,
            ["x", "y"],
            "{name}"
        );
    }
    fx.commit("adopt");
    let sealed = fx.ok(&[
        "flow",
        "station",
        "adopt",
        PLAN,
        "--seal",
        "--session",
        SESSION,
        "--json",
    ]);
    for claim in &claims {
        let row = sealed["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["commitment"] == claim.as_str())
            .unwrap();
        assert_eq!(row["reading"], "cleared", "{sealed}");
    }
    for (name, _, _) in lines {
        assert!(!state_of(&fx, ATOM, name).contains("stale"), "{name}");
    }
}

/// A clearing ruling clears only when its `actor-claim:` is a registered actor claim naming the
/// ruling's own provider: one whose claim does not resolve clears nothing.
#[test]
fn a_clearing_ruling_with_an_unregistered_actor_claim_clears_nothing() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    let claim = fx.claim(&address("A"));
    fx.put(FILE, &file(2, &station("A", "a, reworded")));
    fx.commit("reword");
    let digest = fx.declared().find(&address("A")).unwrap().wording.clone();
    let note = fx.ok(&[
        "flow",
        "note",
        "--on",
        &commitment(&claim),
        "--kind",
        "ruling",
        "--reason",
        "checked against the new words",
        "--wording",
        &digest,
        "--session",
        SESSION,
        "--json",
    ]);
    assert_eq!(state_of(&fx, ATOM, "A"), "claimed");
    // The same ruling, its claim swapped for a CID no register holds, in place of the real one.
    let record = note["record_cid"].as_str().unwrap().to_string();
    let event = fx
        .records()
        .into_iter()
        .find_map(|(cid, r)| match r {
            FlowRecord::Event(e) if cid.to_string() == record => Some(e),
            _ => None,
        })
        .unwrap();
    let ledger = fx.root.join(".eprfs/status/flows.jsonl");
    let text = std::fs::read_to_string(&ledger).unwrap();
    let needle = format!("\"cid\":\"{record}\"");
    assert!(text.contains(&needle));
    let kept: String = text
        .lines()
        .filter(|l| !l.contains(&needle))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(&ledger, kept).unwrap();
    let mut forged = event.clone();
    for slot in forged.classified_as.iter_mut() {
        if slot.starts_with("actor-claim:") {
            *slot = format!("actor-claim:{}", commitment(&claim));
        }
    }
    SidecarFlowStore::open(&fx.root)
        .unwrap()
        .append(FlowRecord::Event(forged))
        .unwrap();
    assert!(
        state_of(&fx, ATOM, "A").contains("stale"),
        "an unregistered claim clears nothing"
    );
}

// ── Order in the readers (§15 item 6) ──────────────────────────────────────────────────────

/// A live station block with an `After:` paragraph.
fn station_after(name: &str, title: &str, after: &str) -> String {
    format!("- **{name}** — {title}\n\n  After: {after}\n\n")
}

/// The waiting reading of `address` in a reading's station row.
fn waiting<'a>(
    reading: &'a flow::reconciliation::Reconciliation,
    address: &str,
) -> Option<&'a flow::station_order::Waiting> {
    assertion(reading, address)
        .station
        .as_ref()
        .and_then(|s| s.waiting.as_ref())
}

/// §6, §15 item 6: on the habit's atom and on its stations file, a station names the stations its
/// `After:` lists with their states and reads waiting until each is fulfilled; the arrival pass
/// puts the station that waits on nothing first, though it is declared later in the file.
#[test]
fn order_a_station_waits_on_its_predecessor_until_it_is_fulfilled() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(
            1,
            &format!(
                "{}{}",
                station_after("B", "b comes after a", "A"),
                station("A", "a comes first")
            ),
        ),
    );
    fx.commit("declare B after A");
    for path in [ATOM, FILE] {
        let reading = fx.reading(path);
        let b = waiting(&reading, &address("B")).expect("B has an After:");
        assert!(b.waiting, "{path}: {b:?}");
        assert_eq!(b.after.len(), 1);
        assert_eq!(
            (b.after[0].address.as_str(), b.after[0].state.as_str()),
            ("alpha/A", "open")
        );
        assert!(
            waiting(&reading, &address("A")).is_none(),
            "A has no After:"
        );
        assert!(
            fx.text(path)
                .contains("after alpha/A (open) — waiting on alpha/A"),
            "{}",
            fx.text(path)
        );
        let json = fx.json(path);
        let row = json["reconciliation"]["assertions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["gap_id"] == "alpha/B")
            .unwrap();
        assert_eq!(row["station"]["waiting"]["waiting"], true, "{row}");
        assert_eq!(row["station"]["waiting"]["after"][0]["state"], "open");
    }
    let next = flow::arrival::pass(&fx.root, 0).unclaimed.next.unwrap();
    assert_eq!(
        (next.address.as_str(), next.line),
        ("alpha/A", 11),
        "A waits on nothing, so it comes before B, declared first"
    );
    assert!(next.waiting_on.is_empty());

    fx.claim(&address("A"));
    fx.fulfil(&address("A"));
    let reading = fx.reading(ATOM);
    assert_eq!(state(&reading, &address("A")), "fulfilled");
    let b = waiting(&reading, &address("B")).unwrap();
    assert!(!b.waiting && b.after[0].done, "{b:?}");
    assert!(fx
        .text(ATOM)
        .contains("after alpha/A (fulfilled) — not waiting"));
    let next = flow::arrival::pass(&fx.root, 0).unclaimed.next.unwrap();
    assert_eq!(next.address, "alpha/B");
    assert!(next.waiting_on.is_empty(), "{next:?}");
}

/// §6: when every open station waits, the waiting one is still named next and says what it waits
/// on; nothing refuses a claim on it.
#[test]
fn order_a_waiting_station_is_named_next_saying_so_and_its_claim_succeeds() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(
            1,
            &format!(
                "{}{}",
                station("A", "a comes first"),
                station_after("B", "b comes after a", "A")
            ),
        ),
    );
    fx.commit("declare B after A");
    fx.claim(&address("A"));
    let pass = flow::arrival::pass(&fx.root, 0);
    assert_eq!(pass.unclaimed.count, 1);
    let next = pass.unclaimed.next.clone().unwrap();
    assert_eq!(next.address, "alpha/B");
    assert_eq!(next.waiting_on, vec!["alpha/A (claimed)".to_string()]);
    let lines = flow::arrival::render(
        Some(Ok(serde_json::to_vec(&pass).unwrap())),
        "nobody",
        &flow::arrival::Generation::Live("nobody".into()),
        0,
    );
    assert!(
        lines.last().unwrap().ends_with(
            "next: alpha/B — b comes after a; waiting on alpha/A (claimed) (every open station \
             waits)"
        ),
        "{lines:?}"
    );
    let claim = fx.claim(&address("B"));
    assert!(!commitment(&claim).is_empty());
    let reading = fx.reading(ATOM);
    assert_eq!(state(&reading, &address("B")), "claimed");
    assert!(waiting(&reading, &address("B")).unwrap().waiting);
}

/// §8: a plan-declared station carries no `After:`; it reads as not waiting, and its JSON row
/// carries no waiting reading.
#[test]
fn order_a_plan_declared_station_reads_as_not_waiting() {
    let fx = Fixture::new(&plan(&[
        &format!("- [ ] **P** — a plan-declared station (serves {OTHER})"),
        &format!("- [ ] **Q** — another plan-declared station (serves {OTHER})"),
    ]));
    let reading = fx.reading(PLAN);
    for name in ["P", "Q"] {
        let row = assertion(&reading, &format!("{OTHER}/{name}"));
        assert!(row.station.as_ref().unwrap().waiting.is_none());
    }
    let json = fx.json(PLAN);
    for row in json["reconciliation"]["assertions"].as_array().unwrap() {
        assert!(row["station"].get("waiting").is_none(), "{row}");
    }
    assert!(!fx.text(PLAN).contains("waiting on"));
    let next = flow::arrival::pass(&fx.root, 0).unclaimed.next.unwrap();
    assert_eq!(next.address, format!("{OTHER}/P"));
    assert!(next.waiting_on.is_empty());
}

/// Review of aaa9f8cd25: a plan that refers only to B shows B's predecessor as the habit's atom
/// shows it, `stale: revalidate` included, though the plan's reading has no row of its own for
/// the predecessor; text and `--json` alike.
fn assert_plan_reads_the_predecessor_as_the_atom(fx: &Fixture, predecessor: &str) {
    let on_atom = state(&fx.reading(ATOM), &address(predecessor));
    assert!(
        on_atom.starts_with("claimed") && on_atom.contains("stale: revalidate"),
        "{on_atom}"
    );
    let on_plan = fx.reading(PLAN);
    assert!(
        !on_plan
            .assertions
            .iter()
            .any(|a| a.gap_id.as_deref() == Some(address(predecessor).as_str())),
        "the plan shows no row for {predecessor}, so its reading is the fallback's"
    );
    let b = waiting(&on_plan, &address("B")).unwrap();
    assert_eq!(b.after[0].address, address(predecessor));
    assert_eq!(b.after[0].state, on_atom);
    assert!(b.waiting);
    let line = format!(
        "after {} ({on_atom}) — waiting on {}",
        address(predecessor),
        address(predecessor)
    );
    assert!(fx.text(PLAN).contains(&line), "{}", fx.text(PLAN));
    let json = fx.json(PLAN);
    let row = json["reconciliation"]["assertions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["gap_id"] == "alpha/B")
        .unwrap();
    assert_eq!(
        row["station"]["waiting"]["after"][0]["state"],
        on_atom.as_str()
    );
}

#[test]
fn order_a_plan_naming_only_b_reads_a_reworded_predecessor_as_stale() {
    let fx = Fixture::new(&plan(&[&line("B", "b comes after a")]));
    let body = |a_title: &str| {
        format!(
            "{}{}",
            station("A", a_title),
            station_after("B", "b comes after a", "A")
        )
    };
    fx.put(FILE, &file(1, &body("a comes first")));
    fx.commit("v1");
    fx.claim(&address("A"));
    fx.put(FILE, &file(2, &body("a comes first, in other words")));
    fx.commit("v2: A reworded");
    assert_plan_reads_the_predecessor_as_the_atom(&fx, "A");
}

#[test]
fn order_a_plan_naming_only_b_reads_a_renamed_predecessor_as_stale() {
    let fx = Fixture::new(&plan(&[&line("B", "b comes after a")]));
    fx.put(
        FILE,
        &file(
            1,
            &format!(
                "{}{}",
                station("A", "a comes first"),
                station_after("B", "b comes after a", "A")
            ),
        ),
    );
    fx.commit("v1");
    fx.claim(&address("A"));
    fx.put(
        FILE,
        &file(
            2,
            &format!(
                "{}{}",
                station_was("A1", "a comes first", "A"),
                station_after("B", "b comes after a", "A1")
            ),
        ),
    );
    fx.commit("v2: A renamed A1");
    assert_plan_reads_the_predecessor_as_the_atom(&fx, "A1");
}

#[test]
fn planning_fulfillment_can_preserve_the_exact_reviewed_revision() {
    let text =
        plan(&[&line("Lenses", "scope")]).replace("serves alpha", "serves planning-converges");
    let fx = Fixture::new(&text);
    fx.put(
        ".epr-meta/planning-converges.habit.md",
        &habit_atom("planning-converges"),
    );
    fx.put(
        ".epr-meta/planning-converges.stations.md",
        &file(1, &station("Lenses", "scope")).replace("habit: alpha", "habit: planning-converges"),
    );
    fx.put("reports/r.md", "# Report");
    let revision = fx.commit("reviewed");
    let on = "planning-converges/Lenses";
    fx.claim(on);
    let out = fx.ok(&[
        "flow",
        "fulfill",
        "--on",
        on,
        "--report",
        "reports/r.md",
        "--status",
        "DONE",
        "--session",
        SESSION,
        "--commit",
        &revision,
        "--defer-planning-tick",
        "--json",
    ]);
    assert_eq!(out["appended"], true, "{out}");
    assert!(out["tick_missing"].as_str().unwrap().contains("deferred"));
    assert_eq!(std::fs::read_to_string(fx.root.join(PLAN)).unwrap(), text);
    assert_eq!(git(&fx.root, &["rev-parse", "HEAD"]), revision);
}
