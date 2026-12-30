//! The stations file (`<dir>/.epr-meta/<id>.stations.md`): its grammar, its parse errors, and the
//! `ProcessSpec` derived from it (design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`
//! §3 and §4, with the landing-1 grammar addendum of 2026-12-10).
//!
//! The derivation tests write each expected `ProcessSpec` out by hand and then assert its CID, so
//! format version 1 is fixed from the start: a change to the derivation, to
//! `Recipe::to_process_spec` or to `ProcessSpec`'s encoding that moves these bytes fails here, and
//! is then a new `epr-stations-version`.
//!
//! The fixtures are in `tests/fixtures/stations/`; two of them are real stations copied from the
//! two CI/CD plans on dev.

use std::path::{Path, PathBuf};

use elohim_epr_cli::flow::stations_file::{
    self, load, parse, process_spec, recipe, spec_cid, ParseError, Rule, StationsFile,
};
use elohim_epr_rea::{EdgeSpec, ProcessSpec, StageSpec, ValidatorRef};

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stations")
}

fn fixture_text(habit: &str) -> String {
    let path = fixture_dir().join(format!("{habit}.stations.md"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Parse a fixture by the habit id its file name carries.
fn fixture(habit: &str) -> StationsFile {
    match parse(habit, &fixture_text(habit)) {
        Ok(file) => file,
        Err(errors) => panic!("fixture {habit} does not parse: {errors:#?}"),
    }
}

fn station(name: &str) -> StageSpec {
    StageSpec {
        name: name.to_string(),
        artifact_kind: "station-evidence".to_string(),
    }
}

fn status(name: &str) -> StageSpec {
    StageSpec {
        name: name.to_string(),
        artifact_kind: "habit-status".to_string(),
    }
}

fn edge(from: &str, to: &str, validators: &[&str]) -> EdgeSpec {
    EdgeSpec {
        from: from.to_string(),
        to: to.to_string(),
        validators: validators
            .iter()
            .map(|id| ValidatorRef { id: id.to_string() })
            .collect(),
        meaningful: true,
    }
}

fn spec(id: &str, version: u32, stages: Vec<StageSpec>, edges: Vec<EdgeSpec>) -> ProcessSpec {
    ProcessSpec {
        id: id.to_string(),
        version,
        stages,
        edges,
    }
}

/// Assert the derived spec equals the hand-written one, then that its CID is the pinned one.
fn assert_derives(file: &StationsFile, expected: &ProcessSpec, cid: &str) {
    assert_eq!(
        &process_spec(file),
        expected,
        "derived spec of {}",
        file.habit
    );
    assert_eq!(
        elohim_epr_rea::atom_cid(expected).unwrap().to_string(),
        cid,
        "CID of the hand-written spec of {}",
        file.habit
    );
    assert_eq!(
        spec_cid(file).unwrap().to_string(),
        cid,
        "spec_cid of {}",
        file.habit
    );
}

/// A file for habit `h`, version 1, whose body starts at line 6.
fn file(body: &str) -> String {
    format!("---\nepr-stations-version: 1\nhabit: h\nversion: 1\n---\n{body}")
}

/// The errors of a text for habit `h`, as (line, rule), asserting there is no partial result.
fn errors(text: &str) -> Vec<(usize, Rule)> {
    match parse("h", text) {
        Ok(file) => panic!("expected parse errors, got {file:#?}"),
        Err(errors) => {
            for e in &errors {
                assert!(!e.message.is_empty(), "{e:?} has no message");
                assert!(e
                    .to_string()
                    .starts_with(&format!("line {}: {}: ", e.line, e.rule)));
            }
            errors.iter().map(|e| (e.line, e.rule)).collect()
        }
    }
}

fn errors_of(body: &str) -> Vec<(usize, Rule)> {
    errors(&file(body))
}

fn parses(text: &str) -> StationsFile {
    parse("h", text).unwrap_or_else(|e| panic!("expected a parse, got {e:#?}"))
}

// ---------------------------------------------------------------------------------------------
// The pinned derivation, one fixture shape each (addendum, "§4 test")
// ---------------------------------------------------------------------------------------------

const CID_EXAMPLE_HABIT: &str = "bafyreiclxvkckdgjjglv2gungtqxh2m65m7mbicw72xeesrajkbsoo4sci";
const CID_NO_BODY: &str = "bafyreifmxg5efzw5dqeelcdt66nufi4hoaz27ufdlvighgckdzk46ljptu";
const CID_RETIRED_ONLY: &str = "bafyreife7yosxk6t4zusafjomtqokop2v7o6id3fknhuljmy4uhyixrvva";
const CID_ONE_STATION: &str = "bafyreiechqceue2dmh7zmzykdnmmf2r3vr2nizrayclf6xkcpsowruu54e";
const CID_CHAIN: &str = "bafyreifrjt5gebeqb6ewdles7mij4feb4m5r473kpwlj2twdg2qjmzjpai";
const CID_DIAMOND: &str = "bafyreih3nlspyo2y3jpqjjafb7z67ovxkmpuu53kczk4atxsqf2564abry";
const CID_ROOT_CHECKS: &str = "bafyreiaqn7qwqm5jt3moitczkmikppcry7lo6sa725ww5esfvhvrt2irsu";
const CID_TWO_UNCONNECTED: &str = "bafyreihitartyhts45ety7ffkfz3fzqqzfsmulheq2mn3ltj7emx3v5jmy";
const CID_CHECKS_UNSORTED: &str = "bafyreibw4p45h2yqvcnnpwtqyfd6a5rqt4rtktsnugpopi2lj2v2w6j6nm";
const CID_PUSH_GATE_PAYS_ONCE: &str = "bafyreicpdv2axel4ipr23mk5bpredntzdwjuyoy3vdylje47exf2xivflm";
const CID_SPRINT_LANDS_EACH_CLOSURE_ONCE: &str =
    "bafyreifnzwijdclq6rdyzwnhvi3xefe2wxvtqofrkofvs6jx7icpnflewe";

/// §3's own example traces to the spec the addendum writes out.
#[test]
fn section_3_example_derives_its_traced_spec() {
    let file = fixture("example-habit");
    let expected = spec(
        "habit:example-habit",
        3,
        vec![
            station("Probe"),
            station("Window"),
            status("green"),
            status("red"),
        ],
        vec![
            edge("red", "Probe", &["gate:orchestrator"]),
            edge(
                "Probe",
                "Window",
                &["concern:example-habit", "gate:orchestrator"],
            ),
            edge("Window", "green", &["habit:example-habit"]),
        ],
    );
    assert_derives(&file, &expected, CID_EXAMPLE_HABIT);
}

#[test]
fn no_body_derives_red_to_green() {
    let file = fixture("no-body");
    assert!(file.stations.is_empty() && file.retired.is_empty());
    let expected = spec(
        "habit:no-body",
        1,
        vec![status("green"), status("red")],
        vec![edge("red", "green", &["habit:no-body"])],
    );
    assert_derives(&file, &expected, CID_NO_BODY);
}

#[test]
fn retired_only_derives_red_to_green() {
    let file = fixture("retired-only");
    let retired: Vec<&str> = file.retired.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(retired, ["Mirror", "Hold"]);
    let expected = spec(
        "habit:retired-only",
        2,
        vec![status("green"), status("red")],
        vec![edge("red", "green", &["habit:retired-only"])],
    );
    assert_derives(&file, &expected, CID_RETIRED_ONLY);
}

#[test]
fn one_station_derives_red_station_green() {
    let file = fixture("one-station");
    let expected = spec(
        "habit:one-station",
        1,
        vec![station("Only"), status("green"), status("red")],
        vec![
            edge("red", "Only", &[]),
            edge("Only", "green", &["habit:one-station"]),
        ],
    );
    assert_derives(&file, &expected, CID_ONE_STATION);
}

#[test]
fn chain_derives_one_edge_per_link() {
    let file = fixture("chain");
    let expected = spec(
        "habit:chain",
        4,
        vec![
            station("First"),
            station("Second"),
            station("Third"),
            status("green"),
            status("red"),
        ],
        vec![
            edge("red", "First", &[]),
            edge("First", "Second", &[]),
            edge("Second", "Third", &[]),
            edge("Third", "green", &["habit:chain"]),
        ],
    );
    assert_derives(&file, &expected, CID_CHAIN);
}

#[test]
fn diamond_derives_checks_on_both_incoming_edges() {
    let file = fixture("diamond");
    let expected = spec(
        "habit:diamond",
        1,
        vec![
            station("Bottom"),
            station("Left"),
            station("Right"),
            station("Top"),
            status("green"),
            status("red"),
        ],
        vec![
            edge("Left", "Bottom", &["gate:eprfs"]),
            edge("Right", "Bottom", &["gate:eprfs"]),
            edge("Top", "Left", &[]),
            edge("Top", "Right", &[]),
            edge("red", "Top", &[]),
            edge("Bottom", "green", &["habit:diamond"]),
        ],
    );
    assert_derives(&file, &expected, CID_DIAMOND);
}

#[test]
fn root_station_carries_its_checks_on_the_edge_from_red() {
    let file = fixture("root-checks");
    let expected = spec(
        "habit:root-checks",
        1,
        vec![station("Root"), status("green"), status("red")],
        vec![
            edge("red", "Root", &["concern:root-checks", "gate:orchestrator"]),
            edge("Root", "green", &["habit:root-checks"]),
        ],
    );
    assert_derives(&file, &expected, CID_ROOT_CHECKS);
}

#[test]
fn two_unconnected_stations_each_run_red_to_green() {
    let file = fixture("two-unconnected");
    let expected = spec(
        "habit:two-unconnected",
        1,
        vec![
            station("Alpha"),
            status("green"),
            status("red"),
            station("zeta"),
        ],
        vec![
            edge("red", "Alpha", &[]),
            edge("Alpha", "green", &["habit:two-unconnected"]),
            edge("zeta", "green", &["habit:two-unconnected"]),
            edge("red", "zeta", &[]),
        ],
    );
    assert_derives(&file, &expected, CID_TWO_UNCONNECTED);
}

#[test]
fn checks_written_unsorted_derive_sorted() {
    let file = fixture("checks-unsorted");
    assert_eq!(
        file.stations[0].checks,
        ["gate:orchestrator", "concern:b-tag", "gate:eprfs"],
        "kept as written"
    );
    let expected = spec(
        "habit:checks-unsorted",
        1,
        vec![station("Gate"), status("green"), status("red")],
        vec![
            edge(
                "red",
                "Gate",
                &["concern:b-tag", "gate:eprfs", "gate:orchestrator"],
            ),
            edge("Gate", "green", &["habit:checks-unsorted"]),
        ],
    );
    assert_derives(&file, &expected, CID_CHECKS_UNSORTED);
}

/// The parent plan's stations that serve `push-gate-pays-once`; `F1r-producer` waits on `A`.
#[test]
fn real_push_gate_pays_once_stations_derive_their_spec() {
    let file = fixture("push-gate-pays-once");
    let names = [
        "A",
        "B",
        "CD-always-run",
        "CD-ci-stage-selection",
        "CD-jenkins-shadow",
        "CD-key-moves",
        "CD-no-fingerprint",
        "CD-read-selects",
        "CD-reading",
        "CD-rust-style-once",
        "F1r-producer",
        "Fence-scope",
    ];
    let mut stages: Vec<StageSpec> = names.iter().copied().map(station).collect();
    stages.extend([status("green"), status("red")]);
    let mut edges = Vec::new();
    for name in names {
        edges.push(match name {
            "F1r-producer" => edge("A", name, &[]),
            _ => edge("red", name, &[]),
        });
    }
    for name in names.iter().filter(|n| **n != "A") {
        edges.push(edge(name, "green", &["habit:push-gate-pays-once"]));
    }
    let expected = spec("habit:push-gate-pays-once", 1, stages, edges);
    assert_derives(&file, &expected, CID_PUSH_GATE_PAYS_ONCE);
}

/// The carry plan's eleven stations and the parent plan's nine that serve
/// `sprint-lands-each-closure-once`, in one file: the parent's `F3` and the carry plan's
/// `F3-exec-root` are two names.
#[test]
fn real_sprint_lands_each_closure_once_stations_derive_their_spec() {
    let file = fixture("sprint-lands-each-closure-once");
    let names = [
        "C",
        "C1",
        "C2",
        "C3",
        "E",
        "F1",
        "F2",
        "F3",
        "F3-exec-root",
        "F3-probe",
        "F3-submodules",
        "F3-transport",
        "F3b-exec-root",
        "F4-ask",
        "F4-ask-unattended",
        "F4-probe",
        "X1",
        "X2",
        "X2b",
        "X3",
    ];
    assert_eq!(file.stations.len(), names.len());
    let mut stages: Vec<StageSpec> = names.iter().copied().map(station).collect();
    stages.extend([status("green"), status("red")]);
    let mut edges: Vec<EdgeSpec> = names.iter().map(|n| edge("red", n, &[])).collect();
    edges.extend(
        names
            .iter()
            .map(|n| edge(n, "green", &["habit:sprint-lands-each-closure-once"])),
    );
    let expected = spec("habit:sprint-lands-each-closure-once", 1, stages, edges);
    assert_derives(&file, &expected, CID_SPRINT_LANDS_EACH_CLOSURE_ONCE);
}

// ---------------------------------------------------------------------------------------------
// One test per derivation rule of §4
// ---------------------------------------------------------------------------------------------

#[test]
fn rule_id_is_habit_id_and_version_is_the_files() {
    let file = fixture("chain");
    let spec = process_spec(&file);
    assert_eq!(spec.id, "habit:chain");
    assert_eq!(spec.version, 4);
    assert_eq!(stations_file::spec_id("chain"), "habit:chain");
}

#[test]
fn rule_stages_are_red_green_and_every_live_station_sorted_by_name_in_byte_order() {
    let names: Vec<String> = process_spec(&fixture("two-unconnected"))
        .stages
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(names, ["Alpha", "green", "red", "zeta"]);
    let retired = process_spec(&fixture("example-habit"));
    assert!(
        retired.stages.iter().all(|s| s.name != "Mirror"),
        "a retired station is no stage"
    );
}

#[test]
fn rule_artifact_kinds_are_station_evidence_and_habit_status() {
    for stage in process_spec(&fixture("diamond")).stages {
        let expected = if stage.name == "red" || stage.name == "green" {
            stations_file::HABIT_STATUS_ARTIFACT_KIND
        } else {
            stations_file::STATION_ARTIFACT_KIND
        };
        assert_eq!(stage.artifact_kind, expected, "{}", stage.name);
    }
}

#[test]
fn rule_edges_are_sorted_by_to_then_from_and_all_meaningful() {
    let edges = process_spec(&fixture("diamond")).edges;
    let pairs: Vec<(&str, &str)> = edges
        .iter()
        .map(|e| (e.to.as_str(), e.from.as_str()))
        .collect();
    let mut sorted = pairs.clone();
    sorted.sort();
    assert_eq!(pairs, sorted);
    assert!(edges.iter().all(|e| e.meaningful));
}

#[test]
fn rule_an_after_entry_is_an_edge_from_it_to_the_station() {
    let edges = process_spec(&fixture("diamond")).edges;
    for (from, to) in [
        ("Top", "Left"),
        ("Top", "Right"),
        ("Left", "Bottom"),
        ("Right", "Bottom"),
    ] {
        assert!(
            edges.iter().any(|e| e.from == from && e.to == to),
            "{from}->{to}"
        );
    }
}

#[test]
fn rule_a_station_with_no_after_has_an_edge_from_red() {
    let edges = process_spec(&fixture("diamond")).edges;
    let from_red: Vec<&str> = edges
        .iter()
        .filter(|e| e.from == "red")
        .map(|e| e.to.as_str())
        .collect();
    assert_eq!(from_red, ["Top"]);
}

#[test]
fn rule_a_station_no_after_names_has_an_edge_to_green() {
    let edges = process_spec(&fixture("diamond")).edges;
    let to_green: Vec<&str> = edges
        .iter()
        .filter(|e| e.to == "green")
        .map(|e| e.from.as_str())
        .collect();
    assert_eq!(to_green, ["Bottom"]);
}

#[test]
fn rule_a_file_with_no_live_station_has_one_edge_red_to_green() {
    for habit in ["no-body", "retired-only"] {
        let edges = process_spec(&fixture(habit)).edges;
        let finish = format!("habit:{habit}");
        assert_eq!(edges, [edge("red", "green", &[finish.as_str()])]);
    }
}

#[test]
fn rule_every_edge_into_a_station_carries_its_checks_sorted() {
    let edges = process_spec(&fixture("diamond")).edges;
    let into_bottom: Vec<&EdgeSpec> = edges.iter().filter(|e| e.to == "Bottom").collect();
    assert_eq!(into_bottom.len(), 2);
    for e in into_bottom {
        assert_eq!(
            e.validators,
            [ValidatorRef {
                id: "gate:eprfs".into()
            }]
        );
    }
    let unsorted = process_spec(&fixture("checks-unsorted")).edges;
    let ids: Vec<&str> = unsorted[0]
        .validators
        .iter()
        .map(|v| v.id.as_str())
        .collect();
    assert_eq!(ids, ["concern:b-tag", "gate:eprfs", "gate:orchestrator"]);
}

#[test]
fn rule_every_edge_into_green_carries_only_the_habit_id() {
    for habit in ["diamond", "two-unconnected", "push-gate-pays-once"] {
        for e in process_spec(&fixture(habit))
            .edges
            .iter()
            .filter(|e| e.to == "green")
        {
            assert_eq!(
                e.validators,
                [ValidatorRef {
                    id: format!("habit:{habit}")
                }]
            );
        }
    }
}

#[test]
fn rule_the_spec_is_the_registry_recipe_s_own() {
    let file = fixture("example-habit");
    assert_eq!(recipe(&file).to_process_spec(), process_spec(&file));
}

#[test]
fn moving_a_station_within_the_file_leaves_the_spec_unchanged() {
    let moved = "---\nepr-stations-version: 1\nhabit: chain\nversion: 4\n---\n\n\
        - **Second** — the middle link.\n\n  After: First\n\n\
        - **First** — the first link.\n\n\
        - **Third** — the last link.\n\n  After: Second\n";
    let moved = parse("chain", moved).unwrap();
    assert_eq!(spec_cid(&moved).unwrap().to_string(), CID_CHAIN);
}

#[test]
fn titles_verify_was_retired_prose_and_requires_env_leave_the_spec_unchanged() {
    let edited = fixture_text("example-habit")
        .replace("the lane's readiness", "whether the lane is ready")
        .replace("answers in under 20 s", "answers in under 10 s")
        .replace("Was: Hold", "Was: other-habit/Hold")
        .replace("version: 3\n", "version: 3\nrequires_env: [shem]\n")
        .replace(
            "compare-and-set window.",
            "compare-and-set window. @requires:shem",
        )
        .replace(
            "## Retired\n",
            "Some prose.\n\n## Retired\n\n- **Gone** — a second reason.\n",
        );
    let edited = parse("example-habit", &edited).unwrap();
    assert_eq!(spec_cid(&edited).unwrap().to_string(), CID_EXAMPLE_HABIT);
}

#[test]
fn a_new_version_moves_the_cid() {
    let text = fixture_text("example-habit").replace("version: 3\n", "version: 4\n");
    let raised = parse("example-habit", &text).unwrap();
    assert_ne!(spec_cid(&raised).unwrap().to_string(), CID_EXAMPLE_HABIT);
}

// ---------------------------------------------------------------------------------------------
// What a parse yields (§3 and the addendum)
// ---------------------------------------------------------------------------------------------

#[test]
fn a_station_s_parts_are_read_as_written() {
    let file = fixture("one-station");
    assert_eq!(file.requires_env, ["household-nodes"]);
    assert_eq!(
        file.stations.len(),
        1,
        "prose and fenced lines declare nothing"
    );
    let only = &file.stations[0];
    assert_eq!(only.name, "Only");
    assert_eq!(only.title, "the habit's single station is declared.");
    assert_eq!(only.requires_env, ["shem"]);
    assert!(only.checks.is_empty() && only.after.is_empty() && only.was.is_empty());
    assert_eq!(
        only.verify.as_deref(),
        Some("  Verify: a reader lists `Only` under this habit\n  and nothing else.")
    );
}

#[test]
fn the_wording_span_is_declaring_then_checks_then_verify_whatever_the_file_order() {
    let only = &fixture("one-station").stations[0];
    assert_eq!(
        only.span,
        "**Only** — the habit's single station is declared. @requires:shem\n  \
         The declaring paragraph runs on to the first blank line.\n\n  \
         Verify: a reader lists `Only` under this habit\n  and nothing else."
    );
    let root = &fixture("root-checks").stations[0];
    assert_eq!(
        root.span,
        "**Root** — a station with no `After:` carries its checks on the edge from `red`.\n\n  \
         **Checks:** gate:orchestrator, concern:root-checks\n\n  \
         **Verify:** written before `Checks:` in the file, and still last in the wording span."
    );
    let window = fixture("example-habit");
    let window = window.station("Window").unwrap();
    assert_eq!(
        window.span,
        "**Window** — a landing holds the lane only for the compare-and-set window.\n\n  \
         Checks: concern:example-habit, gate:orchestrator\n\n  \
         Verify: one landing on a real push holds the lease for under 120 s.",
        "After: and Was: are outside the span"
    );
    assert_eq!(window.wording().len(), only.wording().len());
}

#[test]
fn was_naming_its_own_habit_is_normalized_to_the_bare_name() {
    let file = parses(&file(
        "- **New** — t.\n\n  Was: h/Old, other/Old, Older\n\n## Retired\n\n- **Old** — r.\n",
    ));
    assert_eq!(file.stations[0].was, ["Old", "other/Old", "Older"]);
}

#[test]
fn a_verify_line_inside_the_declaring_paragraph_is_part_of_it() {
    let file = parses(&file("- **A** — t.\n  Verify: a check in words\n"));
    assert_eq!(
        file.stations[0].verify, None,
        "it opens no paragraph of its own"
    );
    assert_eq!(
        file.stations[0].span,
        "**A** — t.\n  Verify: a check in words"
    );
}

/// Before the checkbox rule a plan line in a stations file declared nothing and parsed; it is
/// now refused, so a file never declares less than its author wrote.
#[test]
fn a_plan_checkbox_station_line_is_refused_not_read_as_prose() {
    assert!(parse("h", &file("- [ ] **A** — t (serves h)\n")).is_err());
    let plain = parses(&file(
        "- [ ] a working item with no bold name\n- [x] another\n",
    ));
    assert!(
        plain.stations.is_empty(),
        "a checkbox whose text is not bold stays prose"
    );
}

/// Before the keyword-out-of-place rule, `Checks:` under the station line was read as part of
/// the declaring paragraph, and the station silently had no checks.
#[test]
fn a_checks_line_under_the_station_line_is_refused_not_read_as_prose() {
    assert!(parse("h", &file("- **A** — t.\n  Checks: gate:eprfs\n")).is_err());
}

/// Before the marker fix, `*` or `+` followed by more than one space, or a tab, was prose.
#[test]
fn an_other_marker_item_with_wide_spacing_is_refused_not_read_as_prose() {
    assert!(parse("h", &file("*  **A** — t.\n")).is_err());
    assert!(parse("h", &file("+\t**A** — t.\n")).is_err());
    let bold = parses(&file("**Bold** prose at column 0, and *emphasis*.\n"));
    assert!(
        bold.stations.is_empty(),
        "a bold paragraph is not a list item"
    );
}

/// The four spellings of §3 give the same entries.
#[test]
fn the_four_keyword_spellings_give_the_same_entries() {
    let mut read = Vec::new();
    for keyword in ["Checks:", "**Checks**:", "**Checks:**", "Checks**:"] {
        let text = file(&format!(
            "- **A** — t.\n\n  {keyword} gate:eprfs, concern:x\n"
        ));
        read.push(parses(&text).stations[0].checks.clone());
    }
    assert_eq!(read[0], ["gate:eprfs", "concern:x"]);
    assert_eq!(read[1], read[0]);
    assert_eq!(read[2], read[0]);
    assert_eq!(read[3], read[0]);
}

/// `Checks:** x`, with no opening `**`, is not a spelling: its first entry is `** x`.
#[test]
fn a_closing_bold_with_no_opening_bold_is_refused_in_the_first_entry() {
    assert_eq!(
        errors_of("- **A** — t.\n\n  Checks:** gate:eprfs, concern:x\n"),
        [(8, Rule::ChecksMalformed)]
    );
}

#[test]
fn typed_paragraphs_come_in_any_order_after_prose_and_in_bold_forms() {
    let file = parses(&file(
        "- **A** — t.\n- **B** — u.\n\n  Some prose.\n\n  **Was**: Old\n\n  **Checks:** gate:x\n\n  After**: A\n",
    ));
    let b = file.station("B").unwrap();
    assert_eq!(b.after, ["A"]);
    assert_eq!(b.checks, ["gate:x"]);
    assert_eq!(b.was, ["Old"]);
}

// ---------------------------------------------------------------------------------------------
// One test per parse error
// ---------------------------------------------------------------------------------------------

#[test]
fn error_carriage_return() {
    assert_eq!(
        errors_of("- **A** — t.\r\n\r\n- **B** — u.\n"),
        [(6, Rule::CarriageReturn), (7, Rule::CarriageReturn)]
    );
}

#[test]
fn error_frontmatter_missing() {
    assert_eq!(errors("- **A** — t.\n"), [(1, Rule::FrontmatterMissing)]);
}

#[test]
fn error_frontmatter_unclosed() {
    assert_eq!(
        errors("---\nepr-stations-version: 1\nhabit: h\nversion: 1\n- **A** — t.\n"),
        [(1, Rule::FrontmatterUnclosed)]
    );
}

#[test]
fn error_format_version_missing() {
    assert_eq!(
        errors("---\nhabit: h\nversion: 1\n---\n"),
        [(1, Rule::FormatVersionMissing)]
    );
}

#[test]
fn error_format_version_unknown() {
    for value in ["3", "0", "\"1\"", "01", "one"] {
        let text = format!("---\nepr-stations-version: {value}\nhabit: h\nversion: 1\n---\n");
        assert_eq!(errors(&text), [(2, Rule::FormatVersionUnknown)], "{value}");
    }
}

#[test]
fn error_habit_missing() {
    assert_eq!(
        errors("---\nepr-stations-version: 1\nversion: 1\n---\n"),
        [(1, Rule::HabitMissing)]
    );
    assert_eq!(
        errors("---\nepr-stations-version: 1\nhabit:\nversion: 1\n---\n"),
        [(3, Rule::HabitMissing)]
    );
}

#[test]
fn error_habit_invalid() {
    assert_eq!(
        errors("---\nepr-stations-version: 1\nhabit: H_x\nversion: 1\n---\n"),
        [(3, Rule::HabitInvalid)]
    );
}

#[test]
fn error_habit_mismatch() {
    assert_eq!(
        errors("---\nepr-stations-version: 1\nhabit: other\nversion: 1\n---\n"),
        [(3, Rule::HabitMismatch)]
    );
}

#[test]
fn error_version_missing() {
    assert_eq!(
        errors("---\nepr-stations-version: 1\nhabit: h\n---\n"),
        [(1, Rule::VersionMissing)]
    );
}

#[test]
fn error_version_invalid() {
    for value in [
        "0",
        "-1",
        "+1",
        "\"3\"",
        "'3'",
        "03",
        "1.5",
        "1e3",
        "4294967296",
        "x",
        "",
    ] {
        let text = format!("---\nepr-stations-version: 1\nhabit: h\nversion: {value}\n---\n");
        assert_eq!(
            errors(&text),
            [(4, Rule::VersionInvalid)],
            "version: {value:?}"
        );
    }
    let max = format!(
        "---\nepr-stations-version: 1\nhabit: h\nversion: {}\n---\n",
        u32::MAX
    );
    assert_eq!(parses(&max).version, u32::MAX);
}

#[test]
fn error_retired_heading_repeated() {
    assert_eq!(
        errors_of("## Retired\n\n- **A** — r.\n\n## Retired\n"),
        [(10, Rule::RetiredHeadingRepeated)]
    );
}

#[test]
fn error_retired_heading_misspelt() {
    assert_eq!(
        errors_of("## retired\n\n### Retired\n\n## Retired list\n"),
        [
            (6, Rule::RetiredHeadingMisspelt),
            (8, Rule::RetiredHeadingMisspelt)
        ]
    );
}

#[test]
fn error_station_line_malformed() {
    for line in [
        "- **A — t.",
        "- **a b** — t.",
        "- **-A** — t.",
        "- **A** - t.",
        "- **A**— t.",
        "- **A** —t.",
        "- **A** — ",
        "- **A** —   @requires:shem",
        "- **A**",
    ] {
        assert_eq!(
            errors_of(&format!("{line}\n")),
            [(6, Rule::StationLineMalformed)],
            "{line}"
        );
    }
}

#[test]
fn error_station_marker() {
    assert_eq!(
        errors_of(
            "* **A** — t.\n\n+ **B** — u.\n\n*  **C** — v.\n+\t**D** — w.\n*\t \t**E** — x.\n"
        ),
        [
            (6, Rule::StationMarker),
            (8, Rule::StationMarker),
            (10, Rule::StationMarker),
            (11, Rule::StationMarker),
            (12, Rule::StationMarker),
        ]
    );
}

#[test]
fn error_station_line_malformed_by_a_wide_dash_marker() {
    assert_eq!(
        errors_of("-  **A** — t.\n"),
        [(6, Rule::StationLineMalformed)]
    );
    assert_eq!(
        errors_of("-\t**A** — t.\n"),
        [(6, Rule::StationLineMalformed)]
    );
    assert_eq!(
        errors_of("## Retired\n\n- \t**A** — r.\n"),
        [(8, Rule::RetiredItemMalformed)]
    );
}

/// Before the dash-spacing rule, `-` followed by two spaces or a tab was prose.
#[test]
fn a_wide_dash_station_line_is_refused_not_read_as_prose() {
    assert!(parse("h", &file("-  **A** — t.\n")).is_err());
    assert!(parse("h", &file("-\t**A** — t.\n")).is_err());
    let file = parses(&file("- **A** — t.\n"));
    assert_eq!(
        file.stations[0].name, "A",
        "exactly one space still declares a station"
    );
}

#[test]
fn error_checkbox_in_declaration() {
    assert_eq!(
        errors_of("- [ ] **A** — t.\n- [x] **B** — u.\n- [X]  **C** — v.\n\n## Retired\n\n- [x] **D** — r.\n"),
        [
            (6, Rule::CheckboxInDeclaration),
            (7, Rule::CheckboxInDeclaration),
            (8, Rule::CheckboxInDeclaration),
            (12, Rule::CheckboxInDeclaration),
        ]
    );
}

#[test]
fn error_typed_inside_paragraph() {
    // Under the station line, in a prose paragraph, inside a typed paragraph, in bold forms, and
    // in a retired item's block.
    assert_eq!(
        errors_of(
            "- **A** — t.\n- **B** — title\n  After: A\n\n  Some prose.\n  **Checks:** gate:x\n\n  Checks: gate:y,\n  Was**: Old\n\n## Retired\n\n- **C** — r.\n  After: A\n"
        ),
        [
            (8, Rule::TypedInsideParagraph),
            (11, Rule::TypedInsideParagraph),
            // The continuation line is still joined into the paragraph's entries.
            (13, Rule::ChecksMalformed),
            (14, Rule::TypedInsideParagraph),
            (19, Rule::TypedInsideParagraph),
        ]
    );
    // Verify: is exempt, and outside any station's block the keyword is prose.
    assert!(parse(
        "h",
        &file("- **A** — t.\n  Verify: x\n\n  Prose.\n  Verify: y\n")
    )
    .is_ok());
    assert!(parse(
        "h",
        &file("Preamble.\nChecks: gate:x\n\n# Heading\nAfter: A\n")
    )
    .is_ok());
}

#[test]
fn error_requires_malformed() {
    assert_eq!(
        errors_of("- **A** — t. @requires:Shem\n"),
        [(6, Rule::RequiresMalformed)]
    );
}

#[test]
fn error_requires_misplaced() {
    for line in [
        "- **A** — t. @requires:shem more",
        // Outside a code span: the backtick run before it has no partner, so it is literal.
        "- **A** — t ` @requires:shem more",
        "- **A** — `a` @requires:shem `b`",
    ] {
        assert_eq!(
            errors_of(&format!("{line}\n")),
            [(6, Rule::RequiresMisplaced)],
            "{line}"
        );
    }
}

/// Landing 4, §3: `@requires:` inside a code span is words, neither a tag nor an error. Code spans
/// are paired as §8 pairs them (backtick runs of equal length, left to right on the line; an
/// unmatched run is literal), and a token that opens inside one ends the trailing tags.
#[test]
fn a_requires_mention_inside_a_code_span_is_words() {
    for (line, title, tags) in [
        (
            "- **A** — the on-target station carries `@requires:owned-substrate`",
            "the on-target station carries `@requires:owned-substrate`",
            &[][..],
        ),
        (
            "- **A** — names `@requires:x` and needs it @requires:shem",
            "names `@requires:x` and needs it",
            &["shem"][..],
        ),
        (
            "- **A** — a double ``span ` @requires:x`` here",
            "a double ``span ` @requires:x`` here",
            &[][..],
        ),
        // The last token opens inside a span: words, so no tag is read and none is malformed.
        (
            "- **A** — ends in `a @requires:x`",
            "ends in `a @requires:x`",
            &[][..],
        ),
        (
            "- **A** — ends in `a @requires:Bad`",
            "ends in `a @requires:Bad`",
            &[][..],
        ),
    ] {
        let parsed = parses(&file(&format!("{line}\n")));
        let station = &parsed.stations[0];
        assert_eq!(station.title, title, "{line}");
        assert_eq!(station.requires_env, tags, "{line}");
        assert_eq!(station.span, line[2..], "{line}");
    }
    // A retired reason may mention a tag in a code span, and may not carry one outside it.
    assert!(parse(
        "h",
        &file("## Retired\n\n- **A** — it only named `@requires:shem`.\n")
    )
    .is_ok());
    assert_eq!(
        errors_of("## Retired\n\n- **A** — r @requires:shem\n"),
        [(8, Rule::RetiredItemMalformed)]
    );
}

/// Landing 4, §3: tags split off the end of the line on runs of spaces or tabs, and the bytes
/// between them stay in the wording span.
#[test]
fn tags_split_on_runs_of_spaces_or_tabs_and_keep_their_bytes() {
    for line in [
        "- **A** — t.  @requires:a  @requires:b",
        "- **A** — t. @requires:a\t@requires:b",
        "- **A** — t.\t@requires:a @requires:b",
        "- **A** — t. \t @requires:a\t \t@requires:b \t",
    ] {
        let parsed = parses(&file(&format!("{line}\n")));
        let station = &parsed.stations[0];
        assert_eq!(station.title, "t.", "{line:?}");
        assert_eq!(station.requires_env, ["a", "b"], "{line:?}");
        assert_eq!(station.span, line[2..], "{line:?}");
    }
}

#[test]
fn error_serves_suffix() {
    for line in [
        "- **A** — t. (serves h)",
        "- **A** — t. (serves h) @requires:shem",
    ] {
        assert_eq!(
            errors_of(&format!("{line}\n")),
            [(6, Rule::ServesSuffix)],
            "{line}"
        );
    }
    // Prose that is not a suffix of its own token is title text.
    assert!(parse("h", &file("- **A** — explain(serves h)\n")).is_ok());
}

#[test]
fn error_name_duplicate() {
    assert_eq!(
        errors_of("- **A** — t.\n- **A** — u.\n\n## Retired\n\n- **A** — r.\n"),
        [(7, Rule::NameDuplicate), (11, Rule::NameDuplicate)]
    );
    // Names are compared byte for byte.
    assert!(parse("h", &file("- **A** — t.\n- **a** — u.\n")).is_ok());
}

#[test]
fn error_name_reserved() {
    assert_eq!(
        errors_of("- **red** — t.\n\n## Retired\n\n- **green** — r.\n"),
        [(6, Rule::NameReserved), (10, Rule::NameReserved)]
    );
    assert!(parse("h", &file("- **Red** — t.\n- **GREEN** — u.\n")).is_ok());
}

#[test]
fn error_retired_item_malformed() {
    for line in [
        "- **A** — ",
        "- **A** — r. @requires:shem",
        "- **a b** — r.",
        "- **A** -- r.",
    ] {
        let body = format!("## Retired\n\n{line}\n");
        assert_eq!(
            errors_of(&body),
            [(8, Rule::RetiredItemMalformed)],
            "{line}"
        );
    }
}

#[test]
fn error_retired_typed_paragraph() {
    assert_eq!(
        errors_of("## Retired\n\n- **A** — r.\n\n  Verify: x\n\n  Prose is fine.\n"),
        [(10, Rule::RetiredTypedParagraph)]
    );
}

#[test]
fn error_typed_repeated() {
    assert_eq!(
        errors_of("- **A** — t.\n\n  Checks: gate:a\n\n  Verify: v\n\n  **Checks:** gate:b\n"),
        [(12, Rule::TypedRepeated)]
    );
}

#[test]
fn error_entry_empty() {
    assert_eq!(
        errors_of("- **A** — t.\n- **B** — u.\n\n  After:\n\n  Checks: gate:a,\n\n  Was: , Old\n"),
        [
            (9, Rule::EntryEmpty),
            (11, Rule::EntryEmpty),
            (13, Rule::EntryEmpty)
        ]
    );
}

#[test]
fn error_entry_duplicate() {
    assert_eq!(
        errors_of(
            "- **A** — t.\n- **B** — u.\n\n  Checks: gate:a, gate:a\n\n  After: A,\n  A\n\n  Was: Old, h/Old\n"
        ),
        [(9, Rule::EntryDuplicate), (11, Rule::EntryDuplicate), (14, Rule::EntryDuplicate)]
    );
}

#[test]
fn error_after_unknown() {
    assert_eq!(
        errors_of("- **A** — t.\n\n  After: Missing\n\n- **B** — u.\n\n  After: Gone\n\n## Retired\n\n- **Gone** — r.\n"),
        [(8, Rule::AfterUnknown), (12, Rule::AfterUnknown)]
    );
}

#[test]
fn error_after_cycle() {
    assert_eq!(
        errors_of(
            "- **A** — t.\n\n  After: C\n\n- **B** — u.\n\n  After: A\n\n- **C** — v.\n\n  After: B\n\n- **D** — w.\n\n  After: D\n"
        ),
        [(8, Rule::AfterCycle), (20, Rule::AfterCycle)]
    );
}

#[test]
fn error_was_self() {
    assert_eq!(
        errors_of("- **A** — t.\n\n  Was: A\n\n- **B** — u.\n\n  Was: h/B\n"),
        [(8, Rule::WasSelf), (12, Rule::WasSelf)]
    );
    assert!(parse("h", &file("- **A** — t.\n\n  Was: other/A\n")).is_ok());
}

#[test]
fn error_was_malformed() {
    for entry in ["a b", "H/X", "h/x/y", "/A", "h/", "-A"] {
        let body = format!("- **A** — t.\n\n  Was: {entry}\n");
        assert_eq!(errors_of(&body), [(8, Rule::WasMalformed)], "{entry}");
    }
}

#[test]
fn error_checks_malformed() {
    for entry in [
        "test:x", "gate:", "gate:-x", "concern", "gate:a b", "Gate:x",
    ] {
        let body = format!("- **A** — t.\n\n  Checks: {entry}\n");
        assert_eq!(errors_of(&body), [(8, Rule::ChecksMalformed)], "{entry}");
    }
    assert!(parse(
        "h",
        &file("- **A** — t.\n\n  Checks: gate:a.b_c-d, concern:x\n")
    )
    .is_ok());
}

#[test]
fn error_checks_reserved() {
    assert_eq!(
        errors_of("- **A** — t.\n\n  Checks: habit:h\n"),
        [(8, Rule::ChecksReserved)]
    );
}

#[test]
fn every_error_is_returned_in_file_order_with_no_partial_result() {
    let text = "---\nepr-stations-version: 3\nhabit: other\nversion: 0\n---\n\
        - **red** — t.\n\n  After: Nowhere\n\n* **B** — u.\n\n## retired\n";
    assert_eq!(
        errors(text),
        [
            (2, Rule::FormatVersionUnknown),
            (3, Rule::HabitMismatch),
            (4, Rule::VersionInvalid),
            (6, Rule::NameReserved),
            (8, Rule::AfterUnknown),
            (10, Rule::StationMarker),
            (12, Rule::RetiredHeadingMisspelt),
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// The caller's checks (`load`)
// ---------------------------------------------------------------------------------------------

fn rules(result: Result<StationsFile, Vec<ParseError>>) -> Vec<(usize, Rule)> {
    result
        .unwrap_err()
        .iter()
        .map(|e| (e.line, e.rule))
        .collect()
}

#[test]
fn load_requires_the_habit_atom_beside_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.stations.md");
    std::fs::write(&path, file("- **A** — t.\n")).unwrap();
    assert_eq!(rules(load(&path)), [(1, Rule::HabitAtomMissing)]);
    std::fs::write(dir.path().join("h.habit.md"), "---\nid: h\n---\n").unwrap();
    assert_eq!(load(&path).unwrap().stations[0].name, "A");
}

#[test]
fn load_reports_the_atom_with_the_parse_errors_in_line_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.stations.md");
    std::fs::write(&path, file("- **red** — t.\n")).unwrap();
    assert_eq!(
        rules(load(&path)),
        [(1, Rule::HabitAtomMissing), (6, Rule::NameReserved)]
    );
}

#[test]
fn load_refuses_a_file_not_named_as_a_stations_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.md");
    std::fs::write(&path, file("")).unwrap();
    assert_eq!(rules(load(&path)), [(1, Rule::NotAStationsFile)]);
    assert_eq!(
        rules(load(&dir.path().join("missing.stations.md"))),
        [(1, Rule::Unreadable)]
    );
}

#[test]
fn every_fixture_loads_from_its_own_name() {
    for entry in std::fs::read_dir(fixture_dir()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        let habit = stations_file::habit_of_file_name(&name).expect("fixture name");
        assert_eq!(fixture(habit).habit, habit);
    }
}

/// `parse_layout` (landing 5): each live station's block runs from its line to the next station
/// line or heading, or past the last line; a fence, a blank line inside it included, does not end
/// it. The ranges are the lines the parser read, which the lineage verbs edit.
#[test]
fn layout_places_each_block_and_paragraph_as_the_parser_read_them() {
    use elohim_epr_cli::flow::stations_file::{parse_layout, Typed};
    let text = "---\nepr-stations-version: 1\nhabit: alpha\nversion: 1\n---\n\n- **A** — a\n  more words\n\n  ```\n  fenced\n\n  ```\n\n  Checks: gate:x\n\n## Notes\n\n- **B** — b\n\n  After: A\n";
    let (file, layout) = parse_layout("alpha", text).unwrap();
    assert_eq!(file.stations.len(), 2);
    let a = layout.station("A").unwrap();
    assert_eq!((a.line, a.declaring_end, a.end), (7, 9, 17));
    assert_eq!(a.typed.get(&Typed::Checks), Some(&(15, 16)));
    let b = layout.station("B").unwrap();
    assert_eq!((b.line, b.declaring_end, b.end), (19, 20, 23));
    assert_eq!(b.typed.get(&Typed::After), Some(&(21, 22)));
    assert_eq!(layout.retired_heading, None);
}

#[test]
fn backlog_links_are_v2_metadata_outside_words_and_process() {
    let text = "---\nepr-stations-version: 1\nhabit: h\nversion: 1\n---\n\n- **A** — work\n\n  Verify: proof\n";
    let bare = parse("h", text).unwrap();
    let linked = format!("{text}\n  Satisfies: backlog:a,\n    backlog:b/row-2\n");
    let v1 = parse("h", &linked).unwrap();
    assert_eq!(v1, bare, "v1 reads Satisfies as prose");
    let v2 = parse(
        "h",
        &linked.replace("stations-version: 1", "stations-version: 2"),
    )
    .unwrap();
    assert_eq!(v2.stations[0].satisfies, ["backlog:a", "backlog:b/row-2"]);
    assert_eq!(v2.stations[0].wording(), bare.stations[0].wording());
    assert_eq!(spec_cid(&v2).unwrap(), spec_cid(&bare).unwrap());
}

#[test]
fn v2_refuses_ambiguous_or_misplaced_backlog_links() {
    let header = "---\nepr-stations-version: 2\nhabit: h\nversion: 1\n---\n\n";
    for entry in [
        "backlog:",
        "other:a",
        "backlog:a/row-01",
        "backlog:a/b/row-1",
        "backlog:a/row-",
        "backlog:a b",
    ] {
        assert_eq!(
            errors(&format!("{header}- **A** — work\n\n  Satisfies: {entry}\n")),
            [(9, Rule::SatisfiesMalformed)]
        );
    }
    assert_eq!(
        errors(&format!(
            "{header}- **A** — work\n\n  Satisfies: backlog:a, backlog:a\n"
        )),
        [(9, Rule::EntryDuplicate)]
    );
    assert_eq!(
        errors(&format!(
            "{header}## Retired\n\n- **A** — withdrawn\n\n  Satisfies: backlog:a\n"
        )),
        [(11, Rule::RetiredTypedParagraph)]
    );
}
