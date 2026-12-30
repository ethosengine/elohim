//! The lineage verbs (design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`,
//! §7 "Verbs do the bookkeeping" and §15 landing 5): `epr flow station rename | split | merge |
//! retire`.
//!
//! Each test builds a scratch repository, runs a verb, commits what it wrote, runs `epr flow
//! station check` over that commit, and reads the lineage the reader of §7 then shows. One test per
//! row of §7's table that a verb writes, one per refusal, and one per decision `flow/
//! station_lineage.rs` names (L1 to L9).
#![cfg(unix)]
use elohim_epr_cli::flow::{self, stations};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

const HABIT: &str = "alpha";
const OTHER: &str = "beta";
const PLAN: &str = "genesis/docs/superpowers/plans/lineage.md";
const ATOM: &str = ".epr-meta/alpha.habit.md";
const OTHER_ATOM: &str = ".epr-meta/beta.habit.md";
const FILE: &str = ".epr-meta/alpha.stations.md";
const OTHER_FILE: &str = ".epr-meta/beta.stations.md";
const SESSION: &str = "lineage-fixture";

const RECIPES: &str = "version: 1\nrecipes:\n  - id: fixture\n    version: 1\n    description: Station fixture\n    stages:\n      - {name: spec, artifactKind: 'doc:spec', paths: ['genesis/docs/superpowers/specs/*.md']}\n      - {name: plan, artifactKind: 'doc:plan', paths: ['genesis/docs/superpowers/plans/*.md']}\n    edges: []\n";

fn habit_atom(id: &str) -> String {
    format!("---\nepr-habit-version: 1\nid: {id}\nstatus: red\nactive: true\ninvariant: Stations keep their records\nretire-when: The design retires\nchecks: [echo fixture]\n---\n")
}

/// A stations file of `habit` at `version` with `body`.
fn file_of(habit: &str, version: u32, body: &str) -> String {
    format!("---\nepr-stations-version: 1\nhabit: {habit}\nversion: {version}\n---\n\n{body}")
}

fn file(version: u32, body: &str) -> String {
    file_of(HABIT, version, body)
}

fn station(name: &str, title: &str) -> String {
    format!("- **{name}** — {title}\n\n")
}

fn plan(lines: &[&str]) -> String {
    let mut body = String::from("---\nid: lineage\nkind: work\nstatus: open\n---\n\n# Lineage\n\n");
    for line in lines {
        body.push_str(line);
        body.push_str("\n\n");
    }
    body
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
            "version: 1\nagent: repo:fixture/lineage\n",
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

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join(path)).unwrap()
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

    /// A verb's text output, which must succeed.
    fn says(&self, args: &[&str]) -> String {
        let out = self.epr(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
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

    fn claim(&self, on: &str) -> String {
        self.ok(&["flow", "claim", "--on", on, "--session", SESSION, "--json"])["commitment_cid"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn fulfil(&self, on: &str) {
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
        ]);
    }

    fn reading(&self, path: &str) -> flow::reconciliation::Reconciliation {
        flow::context::context(&self.root, path)
            .unwrap()
            .reconciliation
    }

    fn declared(&self) -> stations::Declared {
        stations::declared(&self.root)
    }

    /// Commit what the verb wrote and run `epr flow station check` over that one commit: it must
    /// pass (item 6 of the brief: a verb writes only what the check passes).
    fn commit_and_check(&self, message: &str) -> String {
        let base = git(&self.root, &["rev-parse", "HEAD"]);
        let tip = self.commit(message);
        let out = self.epr(&["flow", "station", "check", &format!("{base}..{tip}")]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "the check refuses the verb's revision: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        tip
    }

    /// The lineage the reader shows for `address`: `(relation, predecessor)` pairs.
    fn lineage(&self, address: &str) -> Vec<(String, String)> {
        self.declared()
            .find(address)
            .unwrap_or_else(|| panic!("{address} is not declared"))
            .declaration
            .as_ref()
            .unwrap()
            .lineage
            .iter()
            .map(|l| (l.relation.label().to_string(), l.station.clone()))
            .collect()
    }
}

fn address(name: &str) -> String {
    format!("{HABIT}/{name}")
}

fn assertion<'a>(
    reading: &'a flow::reconciliation::Reconciliation,
    address: &str,
) -> &'a flow::reconciliation::Assertion {
    reading
        .assertions
        .iter()
        .find(|a| a.gap_id.as_deref() == Some(address))
        .unwrap_or_else(|| panic!("no assertion {address}"))
}

fn state(fx: &Fixture, path: &str, address: &str) -> String {
    assertion(&fx.reading(path), address)
        .authored_state
        .clone()
        .unwrap_or_default()
}

fn pair(relation: &str, station: &str) -> (String, String) {
    (relation.to_string(), station.to_string())
}

// ── rename ─────────────────────────────────────────────────────────────────────────────────

/// The words of A, in a file a hand wrote: trailing whitespace on the title, a continuation line,
/// a prose paragraph, `Checks:` and `Verify:`. B comes after A.
const HAND_WRITTEN: &str = "- **A** — the first station   \n  continued words\n\n  Some prose about A.\n\n  Checks: gate:orchestrator\n\n  Verify: it holds.\n\n- **B** — the second station\n\n  After: A\n";

/// Row "Renamed P to X" (L3, L5): X is P's bytes with the name changed and `Was: P` after the
/// declaring paragraph; B's `After: A` is rewritten to A1 and nothing else moves. X continues P,
/// P's claim reads stale (the name is in the wording digest), B's claim stays fresh.
#[test]
fn rename_copies_the_words_changes_the_name_and_continues_the_station() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, HAND_WRITTEN));
    fx.commit("v1");
    let on_a = fx.claim(&address("A"));
    fx.claim(&address("B"));
    let out = fx.ok(&["flow", "station", "rename", "alpha/A", "A1", "--json"]);
    assert_eq!(out["declared"][0]["station"], "alpha/A1");
    assert_eq!(out["declared"][0]["reads"], "formerly alpha/A");
    assert_eq!(out["files"][0]["version"], 2);
    assert_eq!(out["after_rewritten"][0], "alpha/B: After: A → A1");
    assert_eq!(
        fx.read(FILE),
        file(
            2,
            "- **A1** — the first station   \n  continued words\n\n  Was: A\n\n  Some prose about A.\n\n  Checks: gate:orchestrator\n\n  Verify: it holds.\n\n- **B** — the second station\n\n  After: A1\n"
        )
    );
    fx.commit_and_check("rename A to A1");
    assert_eq!(
        fx.lineage(&address("A1")),
        vec![pair("formerly", "alpha/A")]
    );
    let reading = fx.reading(ATOM);
    let a1 = assertion(&reading, &address("A1"));
    assert!(a1.commitments.iter().any(|c| c.commitment == on_a));
    let a1_state = a1.authored_state.clone().unwrap();
    assert!(
        a1_state.starts_with("claimed") && a1_state.contains("stale"),
        "{a1_state}"
    );
    assert_eq!(
        state(&fx, ATOM, &address("B")),
        "claimed",
        "After: is outside the wording digest, so B's claim stays fresh"
    );
}

/// L3: a station that already has a `Was:` keeps its place and indentation for the new one, and
/// the station renamed twice continues through both names.
#[test]
fn rename_replaces_an_existing_was_paragraph_in_place() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.says(&["flow", "station", "rename", "alpha/A", "A1"]);
    fx.commit_and_check("A to A1");
    let text = fx.says(&["flow", "station", "rename", "alpha/A1", "A2"]);
    assert!(
        text.contains("declared alpha/A2 (Was: A1): reads formerly alpha/A1"),
        "{text}"
    );
    assert_eq!(fx.read(FILE), file(3, "- **A2** — a\n\n  Was: A1\n\n"));
    fx.commit_and_check("A1 to A2");
    assert_eq!(
        fx.lineage(&address("A2")),
        vec![pair("formerly", "alpha/A1"), pair("formerly", "alpha/A")]
    );
}

/// Row "Moved P to another habit as X" (L4): `rename alpha/P beta/P` edits both files in one
/// write, declares `Was: alpha/P`, and with the same name and words the carried claim reads as
/// it did: not stale.
#[test]
fn a_move_to_another_habit_edits_both_files_and_keeps_the_claim_fresh() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("P", "p  "), station("Q", "q"))),
    );
    fx.put(OTHER_FILE, &file_of(OTHER, 1, &station("Z", "z")));
    fx.commit("v1");
    let on_p = fx.claim(&address("P"));
    assert_eq!(state(&fx, ATOM, &address("P")), "claimed");
    let out = fx.ok(&["flow", "station", "rename", "alpha/P", "beta/P", "--json"]);
    assert_eq!(out["declared"][0]["was"][0], "alpha/P");
    assert_eq!(out["files"].as_array().unwrap().len(), 2);
    assert_eq!(
        out["files"][0]["file"], OTHER_FILE,
        "L10: the file that gains the station is installed first"
    );
    assert_eq!(out["declared"][0]["reads"], "formerly alpha/P");
    assert_eq!(fx.read(FILE), file(2, &station("Q", "q")));
    assert_eq!(
        fx.read(OTHER_FILE),
        file_of(OTHER, 2, "- **Z** — z\n\n- **P** — p  \n\n  Was: alpha/P\n")
    );
    fx.commit_and_check("move P to beta");
    assert_eq!(fx.lineage("beta/P"), vec![pair("formerly", "alpha/P")]);
    let reading = fx.reading(OTHER_ATOM);
    let p = assertion(&reading, "beta/P");
    assert!(p.commitments.iter().any(|c| c.commitment == on_p));
    assert_eq!(p.authored_state.as_deref(), Some("claimed"), "not stale");
}

/// L4: a move into a habit with no stations file is refused naming `adopt`, and nothing is
/// written; so is a move of a station with `After:` entries of its own.
#[test]
fn a_move_needs_the_other_habits_file_and_a_station_with_no_after() {
    let fx = Fixture::new(&plan(&[&format!("- [ ] **Y** — y (serves {OTHER})")]));
    let body = "- **P** — p\n\n- **Q** — q\n\n  After: P\n";
    fx.put(FILE, &file(1, body));
    fx.commit("v1");
    let refused = fx.refused(&["flow", "station", "rename", "alpha/P", "beta/P"]);
    assert!(refused.contains("adopt"), "{refused}");
    assert!(refused.contains(PLAN), "names the plan to adopt: {refused}");
    fx.put(OTHER_FILE, &file_of(OTHER, 1, &station("Y", "y")));
    fx.commit("beta file");
    let refused = fx.refused(&["flow", "station", "rename", "alpha/Q", "beta/Q"]);
    assert!(refused.contains("After: P"), "{refused}");
    let refused = fx.refused(&["flow", "station", "rename", "alpha/P", "beta/P"]);
    assert!(refused.contains("alpha/Q"), "Q depends on P: {refused}");
    assert_eq!(fx.read(FILE), file(1, body));
}

// ── split ──────────────────────────────────────────────────────────────────────────────────

/// Row "Split P into X and Y, P gone" (L7, L8): each new station is written as `add` writes one,
/// with `Was: P`, in P's place; both descend from P, P's claim and delivery are history under
/// each, neither reads fulfilled, and A1 can then be claimed (the story's split scene).
#[test]
fn split_declares_each_part_with_was_and_each_descends() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("A", "a"), station("Z", "z"))),
    );
    fx.commit("v1");
    let on_a = fx.claim(&address("A"));
    fx.fulfil(&address("A"));
    let text = fx.says(&[
        "flow",
        "station",
        "split",
        "alpha/A",
        "A1",
        "A2",
        "--title",
        "the first half",
        "--title",
        "the second half",
        "--checks",
        "gate:orchestrator",
    ]);
    assert!(text.contains("reads descends from alpha/A"), "{text}");
    assert_eq!(
        fx.read(FILE),
        file(
            2,
            "- **A1** — the first half\n\n  Was: A\n\n  Checks: gate:orchestrator\n\n- **A2** — the second half\n\n  Was: A\n\n  Checks: gate:orchestrator\n\n- **Z** — z\n\n"
        )
    );
    fx.commit_and_check("split A");
    for name in ["A1", "A2"] {
        assert_eq!(
            fx.lineage(&address(name)),
            vec![pair("descends from", "alpha/A")]
        );
        let reading = fx.reading(ATOM);
        let row = assertion(&reading, &address(name));
        let history = row
            .commitments
            .iter()
            .find(|c| c.commitment == on_a)
            .unwrap();
        assert_eq!(history.lineage.as_deref(), Some("descends from alpha/A"));
        assert_eq!(row.authored_state.as_deref(), Some("open"), "not fulfilled");
    }
    fx.claim(&address("A1"));
    assert_eq!(state(&fx, ATOM, &address("A1")), "claimed");
}

/// L7, L8: a split names two or more new stations, one `--title` each; options given per station
/// go in order.
#[test]
fn split_takes_a_title_per_name_and_per_station_options_in_order() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("A", "a"), station("Z", "z"))),
    );
    fx.commit("v1");
    let refused = fx.refused(&["flow", "station", "split", "alpha/A", "A1", "--title", "x"]);
    assert!(refused.contains("rename"), "{refused}");
    let refused = fx.refused(&[
        "flow", "station", "split", "alpha/A", "A1", "A2", "--title", "x",
    ]);
    assert!(refused.contains("one --title for each"), "{refused}");
    fx.says(&[
        "flow", "station", "split", "alpha/A", "A1", "A2", "--title", "x", "--title", "y",
        "--after", "Z", "--after", "A1", "--verify", "one", "--verify", "two",
    ]);
    let declared = fx.declared();
    let a1 = declared.find(&address("A1")).unwrap();
    let a2 = declared.find(&address("A2")).unwrap();
    assert_eq!(
        a1.declaration.as_ref().unwrap().after,
        vec!["Z".to_string()]
    );
    assert_eq!(
        a2.declaration.as_ref().unwrap().after,
        vec!["A1".to_string()]
    );
    assert!(a1.span.ends_with("Verify: one"), "{}", a1.span);
    assert!(a2.span.ends_with("Verify: two"), "{}", a2.span);
    fx.commit_and_check("split A with order");
}

// ── merge ──────────────────────────────────────────────────────────────────────────────────

/// Row "Merged P and Q into a new X": X is new with `Was: P, beta/Q`, in P's place; P and Q are
/// gone; both files are edited in one write, and X descends from both.
#[test]
fn merge_across_habits_edits_both_files_and_descends_from_each() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("P", "p"), station("Z", "z"))),
    );
    fx.put(
        OTHER_FILE,
        &file_of(
            OTHER,
            1,
            &format!("{}{}", station("Q", "q"), station("Y", "y")),
        ),
    );
    fx.commit("v1");
    let out = fx.ok(&[
        "flow", "station", "merge", "alpha/P", "beta/Q", "--into", "X", "--title", "p and q",
        "--json",
    ]);
    assert_eq!(out["declared"][0]["station"], "alpha/X");
    assert_eq!(
        out["declared"][0]["reads"],
        "descends from alpha/P, descends from beta/Q"
    );
    assert_eq!(
        fx.read(FILE),
        file(
            2,
            "- **X** — p and q\n\n  Was: P, beta/Q\n\n- **Z** — z\n\n"
        )
    );
    assert_eq!(fx.read(OTHER_FILE), file_of(OTHER, 2, &station("Y", "y")));
    fx.commit_and_check("merge P and Q");
    assert_eq!(
        fx.lineage(&address("X")),
        vec![
            pair("descends from", "alpha/P"),
            pair("descends from", "beta/Q")
        ]
    );
}

/// L7: folding into a station that stays is not a merge; the refusal names `retire --into`.
#[test]
fn merge_into_a_live_station_is_refused_naming_retire() {
    let fx = Fixture::new(&plan(&[]));
    let body = format!(
        "{}{}{}",
        station("P", "p"),
        station("Q", "q"),
        station("R", "r")
    );
    fx.put(FILE, &file(1, &body));
    fx.commit("v1");
    let refused = fx.refused(&[
        "flow", "station", "merge", "alpha/P", "alpha/Q", "--into", "R", "--title", "r",
    ]);
    assert!(refused.contains("retire"), "{refused}");
    assert!(refused.contains("--into alpha/R"), "{refused}");
    assert_eq!(fx.read(FILE), file(1, &body));
}

// ── retire ─────────────────────────────────────────────────────────────────────────────────

/// `retire` (L6): B moves under `## Retired` as `- **B** — <reason>`, its block's paragraphs not
/// carried; its claim reads under `retired: <reason>` and is listed as a claim on a retired
/// station.
#[test]
fn retire_lists_the_station_with_its_reason_and_names_its_open_claim() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(
            1,
            "- **A** — a\n\n- **B** — b\n\n  Checks: gate:orchestrator\n\n  Verify: by hand.\n",
        ),
    );
    fx.commit("v1");
    fx.claim(&address("B"));
    let refused = fx.refused(&["flow", "station", "retire", "alpha/B"]);
    assert!(refused.contains("--reason"), "{refused}");
    let text = fx.says(&[
        "flow",
        "station",
        "retire",
        "alpha/B",
        "--reason",
        "no longer needed",
    ]);
    assert!(text.contains("retired alpha/B"), "{text}");
    assert_eq!(
        fx.read(FILE),
        file(
            2,
            "- **A** — a\n\n## Retired\n\n- **B** — no longer needed\n"
        )
    );
    fx.commit_and_check("retire B");
    let reading = fx.reading(ATOM);
    let b = assertion(&reading, &address("B"));
    assert_eq!(b.naming.as_deref(), Some("retired: no longer needed"));
    assert!(b.issues.iter().any(|i| i == "claim on a retired station"));
    // A second retirement is appended to the list.
    fx.says(&["flow", "station", "retire", "alpha/A", "--reason", "done"]);
    assert_eq!(
        fx.read(FILE),
        file(
            3,
            "## Retired\n\n- **B** — no longer needed\n- **A** — done\n"
        )
    );
    fx.commit_and_check("retire A");
}

/// Station `ledgers-fold-once/Flow-root-retire`: a station no longer live in its stations file
/// (retired by the verb, or dropped from the file with no successor) keeps its row and records in
/// the reconciliation, but its minted intent is offered as no work. B is retired with a standing
/// claim, C with none, and D is dropped by hand with a standing claim: the ACTIONABLE queue of the
/// stations file holds A alone, no gone row asks for a claim or for its owner to resume, and each
/// standing claim is still named, so its claimant is told (review of Flow-root-retire, I1). E is
/// fulfilled, never accepted, then retired: its row names the acceptance still owed rather than
/// reading "none", and whether retiring it discharges that is left to a ruling (M1).
#[test]
fn a_retired_or_dropped_station_is_offered_as_no_work() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(
            1,
            &format!(
                "{}{}{}{}{}",
                station("A", "a"),
                station("B", "b"),
                station("C", "c"),
                station("D", "d"),
                station("E", "e")
            ),
        ),
    );
    fx.commit("v1");
    fx.claim(&address("B"));
    fx.claim(&address("D"));
    fx.claim(&address("E"));
    fx.fulfil(&address("E"));
    fx.says(&[
        "flow",
        "station",
        "retire",
        "alpha/B",
        "--reason",
        "withdrawn",
    ]);
    fx.commit_and_check("retire B");
    fx.says(&[
        "flow", "station", "retire", "alpha/C", "--reason", "dropped",
    ]);
    fx.commit_and_check("retire C");
    fx.says(&[
        "flow",
        "station",
        "retire",
        "alpha/E",
        "--reason",
        "superseded",
    ]);
    fx.commit_and_check("retire E");
    // D is removed by hand: the check refuses such a revision on dev (refusal 4), but a reader
    // must still not offer its intent as work wherever it is read.
    fx.put(
        FILE,
        &file(
            4,
            "- **A** — a\n\n## Retired\n\n- **B** — withdrawn\n- **C** — dropped\n- **E** — superseded\n",
        ),
    );
    fx.commit("drop D by hand");

    for path in [FILE, ATOM] {
        let context = flow::context::context(&fx.root, path).unwrap();
        let offered: Vec<&str> = context
            .actionable
            .ranked
            .iter()
            .chain(&context.actionable.blocked)
            .filter_map(|item| item.gap_id.as_deref())
            .collect();
        assert!(
            offered.iter().all(|id| *id == address("A")),
            "{path}: a gone station is offered as work: {offered:?}"
        );
        let reading = context.reconciliation;
        for (name, reading_line) in [
            ("B", "retired: withdrawn"),
            ("C", "retired: dropped"),
            ("D", "removed in "),
            ("E", "retired: superseded"),
        ] {
            let row = assertion(&reading, &address(name));
            assert!(
                row.naming
                    .as_deref()
                    .is_some_and(|n| n.starts_with(reading_line)),
                "{path} {name}: {:?}",
                row.naming
            );
            assert!(
                !row.remaining_action.contains("claim and implement")
                    && !row
                        .remaining_action
                        .contains("complete missing fulfillment"),
                "{path} {name}: a gone station asks for work: {}",
                row.remaining_action
            );
        }
        // The standing claims on B and D are still named; nothing closes them.
        for (name, issue) in [
            ("B", "claim on a retired station"),
            ("D", "claim on a removed station"),
        ] {
            let row = assertion(&reading, &address(name));
            assert!(
                row.issues.iter().any(|i| i == issue),
                "{path} {name}: a standing claim is not named: {:?}",
                row.issues
            );
        }
        // An acceptance still owed on E is named, and no row that names an open item reads
        // "none"; C, with nothing open, does.
        let e = assertion(&reading, &address("E"));
        assert!(
            e.issues
                .iter()
                .any(|i| i == "fulfilment awaiting acceptance on a retired station"),
            "{path} E: an owed acceptance is not named: {:?}",
            e.issues
        );
        for name in ["B", "D", "E"] {
            let row = assertion(&reading, &address(name));
            assert!(
                !row.remaining_action.starts_with("none"),
                "{path} {name}: names {:?} yet reads {}",
                row.issues,
                row.remaining_action
            );
        }
        assert!(assertion(&reading, &address("C"))
            .remaining_action
            .starts_with("none"));
    }
}

/// Row "Folded Q into an existing X": `retire --into` writes a reason naming X, and X is
/// unchanged.
#[test]
fn retire_into_a_station_that_stays_names_it_and_leaves_it_unchanged() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("Q", "q"), station("X", "x  "))),
    );
    fx.commit("v1");
    let before = fx.declared().find(&address("X")).unwrap().wording.clone();
    let refused = fx.refused(&[
        "flow", "station", "retire", "alpha/Q", "--into", "Nope", "--reason", "r",
    ]);
    assert!(refused.contains("not a live station"), "{refused}");
    fx.says(&[
        "flow",
        "station",
        "retire",
        "alpha/Q",
        "--into",
        "X",
        "--reason",
        "its work is X's",
    ]);
    assert_eq!(
        fx.read(FILE),
        file(
            2,
            "- **X** — x  \n\n## Retired\n\n- **Q** — folded into X: its work is X's\n"
        )
    );
    fx.commit_and_check("fold Q into X");
    assert_eq!(fx.declared().find(&address("X")).unwrap().wording, before);
}

// ── refusals every verb shares ─────────────────────────────────────────────────────────────

/// A habit still read from a plan has no file to edit: every verb names `adopt`.
#[test]
fn every_verb_refuses_a_station_with_no_stations_file_naming_adopt() {
    let fx = Fixture::new(&plan(&[&format!("- [ ] **P** — p (serves {HABIT})")]));
    for args in [
        vec!["rename", "alpha/P", "X"],
        vec!["split", "alpha/P", "X", "Y", "--title", "x", "--title", "y"],
        vec!["retire", "alpha/P", "--reason", "r"],
    ] {
        let mut full = vec!["flow", "station"];
        full.extend(args);
        let refused = fx.refused(&full);
        assert!(
            refused.contains(&format!("epr flow station adopt {PLAN}")),
            "{refused}"
        );
    }
    assert!(!fx.root.join(FILE).exists());
}

/// L1: a new name is refused when the habit's file holds it live or retired, or held it in an
/// earlier revision (refusal 5); a source must be live.
#[test]
fn a_new_name_is_never_one_the_habit_ever_used() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(
            1,
            &format!(
                "{}{}{}## Retired\n\n- **R** — gone\n",
                station("A", "a"),
                station("B", "b"),
                station("C", "c")
            ),
        ),
    );
    fx.commit("v1");
    fx.says(&["flow", "station", "rename", "alpha/C", "C1"]);
    fx.commit_and_check("C to C1");
    for (target, why) in [
        ("B", "declares it live"),
        ("R", "lists it as retired"),
        ("C", "declared it in an earlier revision"),
    ] {
        let refused = fx.refused(&["flow", "station", "rename", "alpha/A", target]);
        assert!(refused.contains(why), "{target}: {refused}");
    }
    let refused = fx.refused(&["flow", "station", "retire", "alpha/R", "--reason", "r"]);
    assert!(refused.contains("is retired"), "{refused}");
    let refused = fx.refused(&["flow", "station", "rename", "alpha/C", "C2"]);
    assert!(refused.contains("not a live station"), "{refused}");
}

/// L2: a file that differs from HEAD is refused, so a verb never builds on an uncommitted birth.
#[test]
fn every_verb_refuses_a_file_that_differs_from_head() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("A", "a")));
    fx.commit("v1");
    fx.says(&["flow", "station", "rename", "alpha/A", "A1"]);
    let edited = fx.read(FILE);
    let refused = fx.refused(&["flow", "station", "rename", "alpha/A1", "A2"]);
    assert!(refused.contains("differs from HEAD"), "{refused}");
    let refused = fx.refused(&["flow", "station", "retire", "alpha/A1", "--reason", "r"]);
    assert!(refused.contains("differs from HEAD"), "{refused}");
    assert_eq!(fx.read(FILE), edited);
}

/// L5: removing a station that a station staying names in `After:` is refused, naming it, for
/// split, merge and retire alike; nothing is written.
#[test]
fn removing_a_station_another_comes_after_is_refused() {
    let fx = Fixture::new(&plan(&[]));
    let body = "- **P** — p\n\n- **Q** — q\n\n- **D** — d\n\n  After: P\n";
    fx.put(FILE, &file(1, body));
    fx.commit("v1");
    for args in [
        vec!["split", "alpha/P", "X", "Y", "--title", "x", "--title", "y"],
        vec!["merge", "alpha/P", "alpha/Q", "--into", "X", "--title", "x"],
        vec!["retire", "alpha/P", "--reason", "r"],
    ] {
        let mut full = vec!["flow", "station"];
        full.extend(args);
        let refused = fx.refused(&full);
        assert!(refused.contains("alpha/D"), "{refused}");
    }
    assert_eq!(fx.read(FILE), file(1, body));
    // Merging the station and the one after it removes both, and is not refused.
    fx.says(&[
        "flow", "station", "merge", "alpha/P", "alpha/D", "--into", "X", "--title", "x",
    ]);
    fx.commit_and_check("merge P and D");
}

// ── the review's four fixes (Codex, 2026-12-12) ────────────────────────────────────────────

/// Fix 1 (L2): a verb refuses while ANY stations file differs from HEAD. Codex's case: another
/// habit's uncommitted file adds `beta/Y` with `Was: alpha/P`; renaming P now would make the new
/// name descend from P instead of continuing it.
#[test]
fn a_verb_refuses_while_any_stations_file_differs_from_head() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("P", "p")));
    fx.put(OTHER_FILE, &file_of(OTHER, 1, &station("Z", "z")));
    fx.commit("v1");
    let dirty = file_of(OTHER, 2, "- **Z** — z\n\n- **Y** — y\n\n  Was: alpha/P\n");
    fx.put(OTHER_FILE, &dirty);
    let refused = fx.refused(&["flow", "station", "rename", "alpha/P", "X"]);
    assert!(refused.contains(OTHER_FILE), "{refused}");
    assert!(refused.contains("differs from HEAD"), "{refused}");
    assert_eq!(fx.read(FILE), file(1, &station("P", "p")));
    assert_eq!(fx.read(OTHER_FILE), dirty);
}

/// A stations file whose prose holds a fenced example of `## Retired` and no retired list.
const FENCED: &str = "- **P** — p\n\n- **Q** — q\n\n  An example of the list:\n\n  ```\n## Retired\n\n- **Old** — gone\n  ```\n";

/// Fix 2 (L6, V5): the heading is the parser's. `retire` opens a real `## Retired` after the
/// fence; a move into such a file, and `add`, place the station after the fence, live.
#[test]
fn a_fenced_retired_heading_is_prose_to_every_verb() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, FENCED));
    fx.put(
        OTHER_FILE,
        &file_of(
            OTHER,
            1,
            &format!("{}{}", station("T", "t"), station("U", "u")),
        ),
    );
    fx.commit("v1");
    fx.says(&["flow", "station", "retire", "alpha/P", "--reason", "done"]);
    assert_eq!(
        fx.read(FILE),
        file(
            2,
            "- **Q** — q\n\n  An example of the list:\n\n  ```\n## Retired\n\n- **Old** — gone\n  ```\n\n## Retired\n\n- **P** — done\n"
        )
    );
    fx.commit_and_check("retire P");
    // A move into a file with the fenced example, and `add`, both land after the fence, live.
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("T", "t")));
    fx.put(OTHER_FILE, &file_of(OTHER, 1, FENCED));
    fx.commit("v1");
    fx.says(&["flow", "station", "rename", "alpha/T", "beta/T"]);
    assert!(
        fx.read(OTHER_FILE)
            .ends_with("  ```\n\n- **T** — t\n\n  Was: alpha/T\n"),
        "{}",
        fx.read(OTHER_FILE)
    );
    fx.commit_and_check("move T");
    assert!(fx
        .declared()
        .find("beta/T")
        .is_some_and(|s| s.declaration.is_some()));
    fx.says(&["flow", "station", "add", "beta/N", "--title", "n"]);
    fx.commit_and_check("add N");
    assert!(
        fx.declared()
            .find("beta/N")
            .is_some_and(|s| s.declaration.is_some()),
        "N is a live station, not prose inside the fence: {}",
        fx.read(OTHER_FILE)
    );
}

/// Fix 3 (L11): a newline or other control character in any text option is refused, and nothing
/// is written; Codex's `--verify` injection declares nothing.
#[test]
fn a_text_option_holding_a_newline_is_refused() {
    let fx = Fixture::new(&plan(&[]));
    let body = format!("{}{}", station("P", "p"), station("Q", "q"));
    fx.put(FILE, &file(1, &body));
    fx.commit("v1");
    let cases: Vec<Vec<&str>> = vec![
        vec![
            "merge",
            "alpha/P",
            "alpha/Q",
            "--into",
            "X",
            "--title",
            "x",
            "--verify",
            "by inspection\n\n- **Z** — extra\n\n  Was: Missing",
        ],
        vec![
            "merge", "alpha/P", "alpha/Q", "--into", "X", "--title", "x\n",
        ],
        vec![
            "split",
            "alpha/P",
            "X",
            "Y",
            "--title",
            "x",
            "--title",
            "y",
            "--checks",
            "gate:a\n\n- **Z** — z",
        ],
        vec![
            "split", "alpha/P", "X", "Y", "--title", "x", "--title", "y", "--after", "Q\tR",
        ],
        vec![
            "split",
            "alpha/P",
            "X",
            "Y",
            "--title",
            "x",
            "--title",
            "y",
            "--requires",
            "a\nb",
        ],
        vec!["retire", "alpha/P", "--reason", "done\n\n- **Z** — z"],
        vec!["add", "alpha/Z", "--title", "z\n\n- **W** — w"],
    ];
    for args in cases {
        let mut full = vec!["flow", "station"];
        full.extend(args.iter().copied());
        let refused = fx.refused(&full);
        assert!(refused.contains("control character"), "{args:?}: {refused}");
    }
    assert_eq!(fx.read(FILE), file(1, &body));
}

/// Fix 4 (L10): a merge across habits installs the file that gains the station first.
#[test]
fn a_merge_installs_the_destination_file_first() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(1, &format!("{}{}", station("P", "p"), station("A", "a"))),
    );
    fx.put(OTHER_FILE, &file_of(OTHER, 1, &station("Q", "q")));
    fx.commit("v1");
    let out = fx.ok(&[
        "flow", "station", "merge", "alpha/P", "beta/Q", "--into", "beta/X", "--title", "x",
        "--json",
    ]);
    assert_eq!(out["files"][0]["file"], OTHER_FILE);
    assert_eq!(out["files"][1]["file"], FILE);
    fx.commit_and_check("merge into beta/X");
    assert_eq!(
        fx.lineage("beta/X"),
        vec![
            pair("descends from", "alpha/P"),
            pair("descends from", "beta/Q")
        ]
    );
}

#[test]
fn satisfy_links_only_future_claims_and_follows_a_move_but_not_a_split() {
    use elohim_epr_rea::{FlowRecord, FlowStore};
    let fx = Fixture::new(&plan(&[]));
    fx.put(FILE, &file(1, &station("P", "p")));
    fx.put(OTHER_FILE, &file_of(OTHER, 1, &station("Z", "z")));
    fx.put(
        "genesis/data/timeline/backlog/work.md",
        "## Row 224 — Needs work\n",
    );
    fx.commit("v1");
    let bind = [
        "flow",
        "station",
        "satisfy",
        "alpha/P",
        "backlog:work/row-224",
        "--json",
    ];
    let result = fx.ok(&bind);
    assert_eq!(result["version"], 2);
    assert_eq!(result["written"], true);
    assert_eq!(fx.ok(&bind)["written"], false);
    fx.commit_and_check("enable v2 and link row 224");
    let commitment = fx.claim("alpha/P");
    assert_eq!(
        fx.claim("alpha/P"),
        commitment,
        "same linked claim is a no-op"
    );
    let records = flow::ledger_view::LocalFlowStore::open(&fx.root)
        .unwrap()
        .records()
        .unwrap();
    let (_, FlowRecord::Commitment(c)) = records
        .iter()
        .find(|(id, _)| id.to_string() == commitment)
        .unwrap()
    else {
        panic!("claim must be a commitment")
    };
    assert_eq!(
        c.satisfies,
        [
            stations::intent_for("alpha", "P").unwrap().0,
            flow::backlog::intent_for("work", Some(224)).unwrap().0
        ]
    );
    fx.ok(&[
        "flow",
        "station",
        "satisfy",
        "alpha/P",
        "backlog:work",
        "--json",
    ]);
    fx.commit_and_check("additional link");
    let report = flow::backlog::report(&fx.root).unwrap();
    assert_eq!(
        report.items[0].state, "open",
        "new link cannot rewrite the earlier claim"
    );
    assert_eq!(report.items[1].state, "claimed");
    fx.ok(&["flow", "station", "rename", "alpha/P", "beta/X", "--json"]);
    fx.commit_and_check("move to a v1 destination");
    assert!(fx
        .read(OTHER_FILE)
        .contains("Satisfies: backlog:work/row-224, backlog:work"));
    assert!(fx.read(OTHER_FILE).contains("epr-stations-version: 2"));
    fx.ok(&[
        "flow", "station", "split", "beta/X", "Y", "W", "--title", "first", "--title", "second",
        "--json",
    ]);
    fx.commit_and_check("split does not inherit links");
    assert!(!fx.read(OTHER_FILE).contains("Satisfies:"));
}

#[test]
fn missing_or_duplicated_backlog_target_refuses_before_write_or_claim() {
    let fx = Fixture::new(&plan(&[]));
    let initial = file(1, &station("P", "p"));
    fx.put(FILE, &initial);
    fx.put(
        "genesis/data/timeline/backlog/work.md",
        "## Row 1 — a\n## Row 1 — b\n",
    );
    fx.commit("v1");
    for target in [
        "backlog:work/row-1",
        "backlog:work/row-2",
        "backlog:missing",
    ] {
        fx.refused(&["flow", "station", "satisfy", "alpha/P", target]);
        assert_eq!(fx.read(FILE), initial);
    }
    let bad = format!(
        "{}  Satisfies: backlog:work/row-1\n",
        initial.replace("stations-version: 1", "stations-version: 2")
    );
    fx.put(FILE, &bad);
    fx.commit("stale link");
    let refused = fx.refused(&["flow", "claim", "--on", "alpha/P", "--session", SESSION]);
    assert!(
        refused.contains("missing or duplicated backlog row"),
        "{refused}"
    );
}

#[test]
fn planning_pages_only_members_and_does_not_close_delivery_from_remediation() {
    let fx = Fixture::new(&plan(&[
        "- [ ] **A** — repair the plan (serves planning-converges)",
        "- [ ] **B** — deliver (serves alpha)",
    ]));
    let repair = ".epr-meta/planning-converges.stations.md";
    fx.put(
        ".epr-meta/planning-converges.habit.md",
        &habit_atom("planning-converges"),
    );
    fx.put(
        repair,
        &file_of("planning-converges", 1, &station("A", "repair the plan")),
    );
    fx.put(
        FILE,
        &file(
            1,
            &format!("{}{}", station("B", "deliver"), station("C", "unrelated")),
        ),
    );
    fx.put(
        "genesis/data/timeline/backlog/work.md",
        "## Row 1 — deliver\n## Row 2 — verify\n",
    );
    fx.commit("three stations, two in scope");
    let before = fx.read(repair);
    let refused = fx.refused(&[
        "flow",
        "station",
        "satisfy",
        "planning-converges/A",
        "backlog:work",
    ]);
    assert!(refused.contains("remediation-binding"), "{refused}");
    assert_eq!(fx.read(repair), before);
    fx.ok(&[
        "flow",
        "station",
        "satisfy",
        "alpha/B",
        "backlog:work/row-1",
        "backlog:work/row-2",
        "--json",
    ]);
    fx.ok(&[
        "flow",
        "station",
        "satisfy",
        "alpha/C",
        "backlog:work",
        "--json",
    ]);
    fx.commit_and_check("bind only product work");
    fx.claim("planning-converges/A");
    fx.fulfil("planning-converges/A");
    assert!(flow::backlog::report(&fx.root)
        .unwrap()
        .items
        .iter()
        .all(|i| i.state == "open"));
    let page = |offset| {
        fx.ok(&[
            "flow", "planning", "--on", PLAN, "--limit", "1", "--offset", offset, "--json",
        ])
    };
    let first = page("0");
    let next = page("1");
    assert_eq!(first["stations"]["total"], 2);
    assert_eq!(first["stations"]["nextOffset"], 1);
    assert_eq!(first["stations"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(first["stations"]["items"][0]["address"], "alpha/B");
    assert_eq!(
        next["stations"]["items"][0]["address"],
        "planning-converges/A"
    );
    assert!(next["stations"]["nextOffset"].is_null());
    assert_eq!(first["links"]["total"], 2);
    assert_eq!(first["links"]["items"][0], "backlog:work/row-1");
    assert_eq!(next["links"]["items"][0], "backlog:work/row-2");
    assert_eq!(first["summary"]["device"]["fulfilled"], 1);
    assert_eq!(first["summary"]["household"]["no claim"], 1);
    assert!(first["issues"]["items"].is_array());
    let beyond = page("20");
    assert!(beyond["stations"]["items"].as_array().unwrap().is_empty());
    assert_eq!(beyond["links"]["total"], 2);
}

#[test]
fn planning_keeps_an_unadopted_plan_visible_without_expanding_its_links() {
    let fx = Fixture::new("---\nid: legacy\nstatus: active\nrelatedNodeIds: [other]\n---\n# A story without stations\n");
    let read = || fx.ok(&["flow", "planning", "--on", PLAN, "--json"]);
    let before = read();
    assert_eq!(before["stations"]["total"], 0);
    assert_eq!(before["links"]["items"], serde_json::json!(["other"]));
    assert!(before["issues"]["total"].as_u64().unwrap() > 0);
    fx.put(FILE, &file(1, &station("Separate", "other flow")));
    fx.commit("other feature gains a station");
    let after = read();
    for key in ["scope", "cid", "links", "stations", "summary"] {
        assert_eq!(before[key], after[key], "{key}");
    }
    for bad in ["0", "21", "not-a-count"] {
        fx.refused(&["flow", "planning", "--on", PLAN, "--limit", bad]);
    }
    fx.refused(&["flow", "planning", "--inventory", "--on", PLAN]);
    fx.refused(&["flow", "planning"]);
}

#[test]
fn simultaneous_stations_answering_the_same_need_show_the_overlap() {
    let fx = Fixture::new(&plan(&[]));
    fx.put(
        FILE,
        &file(
            1,
            &format!("{}{}", station("A", "one"), station("B", "two")),
        ),
    );
    fx.put("genesis/data/timeline/backlog/need.md", "# One ask\n");
    fx.commit("separate work");
    for address in ["alpha/A", "alpha/B"] {
        fx.ok(&[
            "flow",
            "station",
            "satisfy",
            address,
            "backlog:need",
            "--json",
        ]);
        fx.commit_and_check("declare the shared ask");
    }
    let first = fx.claim("alpha/A");
    let other = fx.ok(&[
        "flow",
        "claim",
        "--on",
        "alpha/B",
        "--session",
        SESSION,
        "--json",
    ]);
    assert!(other["warnings"].to_string().contains(&first), "{other}");
    let read = fx.ok(&["flow", "backlog", "--item", "backlog:need", "--json"]);
    let item = &read["items"][0];
    assert_eq!(item["commitments"].as_array().unwrap().len(), 2);
    assert_eq!(item["stations"].as_array().unwrap().len(), 2);
}
