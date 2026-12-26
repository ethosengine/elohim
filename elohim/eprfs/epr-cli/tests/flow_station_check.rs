//! `epr flow station check <base>..<tip>`: the ten refusals of §5 of the design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`.
//!
//! Each case builds a scratch repository and commits revisions into it. Every refusal has a
//! refusing case and a passing case beside it. Where a refusal speaks of any earlier revision (2, 5
//! and 7), the earlier revision is committed before `<base>`, so the check is shown to read the
//! history before the range. The decisions the module documents (D1 to D8) each have a case.

use std::path::{Path, PathBuf};
use std::process::Command;

use elohim_epr_cli::flow::station_check::{self, Report, EXIT_REFUSED};
use tempfile::TempDir;

const ALPHA: &str = "a/.epr-meta/alpha.stations.md";
const ALPHA_ATOM: &str = "a/.epr-meta/alpha.habit.md";
const BETA: &str = "b/.epr-meta/beta.stations.md";
const BETA_ATOM: &str = "b/.epr-meta/beta.habit.md";
const RECIPES: &str = "version: 1\nrecipes:\n  - id: fixture\n    version: 1\n    description: Station fixture\n    stages:\n      - {name: plan, artifactKind: 'doc:plan', paths: ['genesis/docs/superpowers/plans/*.md']}\n    edges: []\n";

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

struct Repo {
    dir: TempDir,
    root: PathBuf,
}

fn git(root: &Path, args: &[&str]) -> String {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .env("GIT_AUTHOR_NAME", "Fixture Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.test")
        .env("GIT_COMMITTER_NAME", "Fixture Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.test")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn atom(id: &str) -> String {
    format!(
        "---\nepr-habit-version: 1\nid: {id}\ninvariant: {id} holds\nstatus: red\nactive: false\n\
         checks: [echo fixture]\nretire-when: when {id} is superseded\n---\nledger\n"
    )
}

impl Repo {
    /// A repository whose first commit holds the atoms of habits `alpha` and `beta`.
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q"]);
        let repo = Self { dir, root };
        repo.write(ALPHA_ATOM, &atom("alpha"));
        repo.write(BETA_ATOM, &atom("beta"));
        repo.commit("root");
        repo
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn remove(&self, rel: &str) {
        std::fs::remove_file(self.root.join(rel)).unwrap();
    }

    fn rename(&self, from: &str, to: &str) {
        let to = self.root.join(to);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::rename(self.root.join(from), to).unwrap();
    }

    /// Commit everything and return the new HEAD.
    fn commit(&self, message: &str) -> String {
        git(&self.root, &["add", "-A"]);
        git(
            &self.root,
            &[
                "commit",
                "-q",
                "--allow-empty",
                "--no-verify",
                "-m",
                message,
            ],
        );
        git(&self.root, &["rev-parse", "HEAD"])
    }

    fn check(&self, base: &str, tip: &str) -> Report {
        station_check::check(&self.root, &format!("{base}..{tip}")).expect("the check runs")
    }
}

/// A stations file of `habit` at `version` with `body` after the frontmatter.
fn stations(habit: &str, version: u32, body: &str) -> String {
    format!("---\nepr-stations-version: 1\nhabit: {habit}\nversion: {version}\n---\n\n{body}")
}

/// A live station with no typed paragraph.
fn st(name: &str) -> String {
    format!("- **{name}** — {name} is built.\n\n")
}

/// A live station with a `Was:` paragraph.
fn st_was(name: &str, was: &str) -> String {
    format!("- **{name}** — {name} is built.\n\n  Was: {was}\n\n")
}

/// A live station with an `After:` paragraph.
fn st_after(name: &str, after: &str) -> String {
    format!("- **{name}** — {name} is built.\n\n  After: {after}\n\n")
}

/// The retired list.
fn retired(items: &[(&str, &str)]) -> String {
    let mut out = String::from("## Retired\n\n");
    for (name, reason) in items {
        out.push_str(&format!("- **{name}** — {reason}\n"));
    }
    out
}

/// The refusal numbers in a report, sorted and without repeats.
fn numbers(report: &Report) -> Vec<u8> {
    let mut out: Vec<u8> = report.refusals.iter().map(|r| r.refusal).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn passes(report: &Report) {
    assert!(
        !report.refused(),
        "expected nothing refused, got:\n{}",
        report.render()
    );
}

// ---------------------------------------------------------------------------------------------
// The range
// ---------------------------------------------------------------------------------------------

#[test]
fn a_range_with_no_stations_file_passes() {
    let repo = Repo::new();
    let base = repo.commit("empty");
    repo.write("README.md", "hello\n");
    repo.write(ALPHA_ATOM, &format!("{}more ledger\n", atom("alpha")));
    let tip = repo.commit("unrelated");
    let report = repo.check(&base, &tip);
    passes(&report);
    assert!(report.judged.is_empty());
}

#[test]
fn a_new_well_formed_file_passes_and_its_revision_is_judged() {
    let repo = Repo::new();
    let base = repo.commit("empty");
    repo.write(ALPHA, &stations("alpha", 1, &st("Probe")));
    let tip = repo.commit("declare");
    let report = repo.check(&base, &tip);
    passes(&report);
    assert_eq!(report.judged, vec![tip]);
}

#[test]
fn something_other_than_a_range_is_an_argument_error() {
    let repo = Repo::new();
    assert!(station_check::check(&repo.root, "HEAD").is_err());
    assert!(station_check::check(&repo.root, "HEAD...HEAD").is_err());
    assert!(station_check::check(&repo.root, "nowhere..HEAD").is_err());
}

// ---------------------------------------------------------------------------------------------
// 1. The file does not parse
// ---------------------------------------------------------------------------------------------

#[test]
fn refusal_1_a_file_that_does_not_parse() {
    let repo = Repo::new();
    let base = repo.commit("empty");
    repo.write(
        ALPHA,
        "---\nepr-stations-version: 1\nhabit: alpha\nversion: 0\n---\n",
    );
    let tip = repo.commit("bad version");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![1]);
    let refusal = &report.refusals[0];
    assert_eq!(refusal.line, Some(4));
    assert_eq!(refusal.path, ALPHA);
    assert!(refusal.message.contains("version-invalid"), "{refusal}");
}

#[test]
fn refusal_1_passing_beside_it() {
    let repo = Repo::new();
    let base = repo.commit("empty");
    repo.write(ALPHA, &stations("alpha", 1, ""));
    let tip = repo.commit("good version");
    passes(&repo.check(&base, &tip));
}

#[test]
fn refusal_1_an_atom_moved_away_leaves_its_stations_file_without_one() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("Probe")));
    let base = repo.commit("declare");
    repo.rename(ALPHA_ATOM, "elsewhere/.epr-meta/alpha.habit.md");
    let tip = repo.commit("move the atom only");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![1]);
    assert!(
        report.refusals[0].message.contains("habit-atom-missing"),
        "{}",
        report.render()
    );
}

#[test]
fn refusal_1_an_atom_removed_leaves_its_stations_file_without_one() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, ""));
    let base = repo.commit("declare");
    repo.remove(ALPHA_ATOM);
    let tip = repo.commit("remove the atom only");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![1]);
    assert!(report.refusals[0].message.contains("habit-atom-missing"));
}

#[test]
fn an_atom_and_its_stations_file_moved_together_pass() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("Probe")));
    let base = repo.commit("declare");
    repo.rename(ALPHA_ATOM, "z/.epr-meta/alpha.habit.md");
    repo.rename(ALPHA, "z/.epr-meta/alpha.stations.md");
    let tip = repo.commit("move both");
    passes(&repo.check(&base, &tip));
}

#[test]
fn a_revision_that_only_adds_an_atom_is_not_judged() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("Probe")));
    repo.commit("declare");
    repo.remove(ALPHA_ATOM);
    let base = repo.commit("before the check: the atom removed, the file left");
    repo.write(ALPHA_ATOM, &atom("alpha"));
    let added = repo.commit("the atom added back beside the file");
    let report = repo.check(&base, &added);
    assert!(report.judged.is_empty(), "{:?}", report.judged);
    passes(&report);
    // The history still follows the file: its next change is compared with `Probe` at 1.
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("Probe"), st("Q"))),
    );
    let next = repo.commit("Q added without a higher version");
    let report = repo.check(&added, &next);
    assert_eq!(report.judged, vec![next]);
    assert_eq!(numbers(&report), vec![3]);
}

#[test]
fn an_edit_to_an_atom_is_not_judged() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("Probe")));
    let base = repo.commit("declare");
    repo.write(ALPHA_ATOM, &format!("{}a delta\n", atom("alpha")));
    let tip = repo.commit("a habit delta");
    let report = repo.check(&base, &tip);
    assert!(report.judged.is_empty(), "{:?}", report.judged);
    passes(&report);
}

/// A dropped live station in a file whose directory name holds `byte`: refused under 4.
fn a_dropped_station_under_a_directory_holding(byte: char) {
    let repo = Repo::new();
    let dir = format!("r{byte}s/.epr-meta");
    let file = format!("{dir}/gamma.stations.md");
    repo.write(&format!("{dir}/gamma.habit.md"), &atom("gamma"));
    repo.write(&file, &stations("gamma", 1, &st("A")));
    let base = repo.commit("gamma");
    repo.write(&file, &stations("gamma", 2, ""));
    let tip = repo.commit("A dropped without a word");
    let report = repo.check(&base, &tip);
    assert_eq!(report.judged, vec![tip.clone()]);
    assert_eq!(numbers(&report), vec![4], "{}", report.render());
    assert_eq!(report.refusals[0].path, file);
}

/// Records are framed by token shape, never by a byte a path may hold (here 0x1e).
#[test]
fn a_stations_file_under_a_directory_whose_name_holds_0x1e_is_read() {
    a_dropped_station_under_a_directory_holding('\u{1e}');
}

/// Blobs are read by object ID, so a newline in a path does not split a `cat-file` request.
#[test]
fn a_stations_file_under_a_directory_whose_name_holds_a_newline_is_read() {
    a_dropped_station_under_a_directory_holding('\n');
}

impl Repo {
    /// Write `text` at a path given as raw bytes (not necessarily UTF-8).
    fn write_bytes(&self, rel: &[u8], text: &str) {
        use std::os::unix::ffi::OsStrExt;
        let path = self.root.join(std::ffi::OsStr::from_bytes(rel));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// A path the check must read that is not UTF-8 refuses its revision under 1: decoded lossily,
/// directories named with 0xfe and 0xff would both read as U+FFFD, and the file would pair with
/// an unrelated atom.
#[test]
fn refusal_1_a_stations_file_whose_path_is_not_utf8() {
    let repo = Repo::new();
    let base = repo.commit("before");
    repo.write_bytes(
        b"r\xfes/.epr-meta/gamma.stations.md",
        &stations("gamma", 1, &st("A")),
    );
    repo.write_bytes(b"r\xffs/.epr-meta/gamma.habit.md", &atom("gamma"));
    let tip = repo.commit("gamma's file under 0xfe, an atom under 0xff");
    let report = repo.check(&base, &tip);
    assert_eq!(report.judged, vec![tip.clone()]);
    assert_eq!(numbers(&report), vec![1], "{}", report.render());
    let paths: Vec<&str> = report.refusals.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "r\\xfes/.epr-meta/gamma.stations.md",
            "r\\xffs/.epr-meta/gamma.habit.md"
        ],
        "every path in the revision's changes that is not UTF-8 refuses it"
    );
    let line = report.refusals[0].to_string();
    assert!(
        line.ends_with(
            "refusal 1: the path is not UTF-8, so the check cannot know which habit it belongs \
             to — rename it"
        ),
        "{line}"
    );
}

/// A revision is chosen by the bytes of its paths: one whose only change is a stations file
/// created in a directory that is not UTF-8 is read, and refused under 1, never skipped.
#[test]
fn refusal_1_a_stations_file_created_alone_in_a_directory_that_is_not_utf8() {
    let repo = Repo::new();
    let base = repo.commit("before");
    repo.write_bytes(
        b"r\xfes/.epr-meta/gamma.stations.md",
        &stations("gamma", 1, &st("A")),
    );
    let tip = repo.commit("gamma's file under 0xfe, nothing else");
    let report = repo.check(&base, &tip);
    assert_eq!(report.judged, vec![tip.clone()]);
    assert_eq!(numbers(&report), vec![1], "{}", report.render());
    assert_eq!(
        report.refusals[0].path,
        "r\\xfes/.epr-meta/gamma.stations.md"
    );
}

/// Codex's third confirmation, first counterexample: a stations file removed while its atom
/// moves into a directory that is not UTF-8. Dropping the destination would leave no atom in the
/// tree, and the removal would pass where refusal 9 applies; the moved atom's path refuses the
/// revision under 1.
#[test]
fn refusal_1_an_atom_moved_into_a_directory_that_is_not_utf8_as_its_file_is_removed() {
    let repo = Repo::new();
    repo.write("g/.epr-meta/gamma.habit.md", &atom("gamma"));
    repo.write("g/.epr-meta/gamma.stations.md", &stations("gamma", 1, ""));
    let base = repo.commit("gamma, an empty stations file beside its atom");
    repo.remove("g/.epr-meta/gamma.stations.md");
    repo.remove("g/.epr-meta/gamma.habit.md");
    repo.write_bytes(b"r\xffs/.epr-meta/gamma.habit.md", &atom("gamma"));
    let tip = repo.commit("the file removed, the atom moved under 0xff");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![1], "{}", report.render());
    let paths: Vec<&str> = report.refusals.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(
        paths,
        vec!["r\\xffs/.epr-meta/gamma.habit.md"],
        "{}",
        report.render()
    );
}

/// Codex's third confirmation, second counterexample: `plans/?.md` selects `plans/<0xff>.md` on
/// its bytes, where the escaped text (four characters) would not match and the plan would be
/// skipped without a word.
#[test]
fn refusal_1_a_plan_a_pattern_selects_on_its_bytes_is_never_skipped() {
    let repo = Repo::new();
    repo.write(
        ".claude/epr-meta/recipes.yaml",
        &RECIPES.replace("genesis/docs/superpowers/plans/*.md", "plans/?.md"),
    );
    repo.write_bytes(
        b"plans/\xff.md",
        "---\nserves: [alpha]\n---\n\n- [ ] **A — the first**\n",
    );
    let base = repo.commit("a plan for alpha under a one-byte name that is not UTF-8");
    repo.write(ALPHA, &stations("alpha", 1, &st("C")));
    let tip = repo.commit("alpha's file loads for the first time");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![1], "{}", report.render());
    assert_eq!(report.refusals[0].path, "plans/\\xff.md");
    assert_eq!(report.refusals[0].cure, "rename it");
}

/// §5's one rule covers any path a read revision changes, not only stations files and atoms.
#[test]
fn refusal_1_any_path_a_read_revision_changes_that_is_not_utf8() {
    let repo = Repo::new();
    let base = repo.commit("before");
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    repo.write_bytes(b"notes/\xfe.txt", "a note\n");
    let tip = repo.commit("alpha declared, and a note under a name that is not UTF-8");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![1], "{}", report.render());
    assert_eq!(report.refusals[0].path, "notes/\\xfe.txt");
}

/// Codex's fourth confirmation: a revision selected only by an atom deleted where no stations
/// file stands, which also adds a path that is not UTF-8, is scanned and refused under 1, though
/// it reads no habit.
#[test]
fn refusal_1_an_atom_deleted_beside_a_path_that_is_not_utf8_with_no_stations_file() {
    let repo = Repo::new();
    let base = repo.commit("before: alpha's atom, no stations file");
    repo.remove(ALPHA_ATOM);
    repo.write_bytes(b"notes/\xff.txt", "a note\n");
    let tip = repo.commit("alpha's atom deleted, a note under a name that is not UTF-8");
    let report = repo.check(&base, &tip);
    assert_eq!(report.judged, vec![tip.clone()]);
    assert_eq!(numbers(&report), vec![1], "{}", report.render());
    assert_eq!(report.refusals[0].path, "notes/\\xff.txt");
}

/// A revision the check does not read is not refused for such a path elsewhere.
#[test]
fn a_revision_the_check_does_not_read_passes_beside_a_path_that_is_not_utf8() {
    let repo = Repo::new();
    let base = repo.commit("before");
    repo.write_bytes(b"notes/\xfe.txt", "a note\n");
    let tip = repo.commit("a note under a name that is not UTF-8, no stations file");
    passes(&repo.check(&base, &tip));
}

#[test]
fn two_paths_that_are_not_utf8_never_print_alike() {
    let repo = Repo::new();
    let base = repo.commit("before");
    repo.write_bytes(
        b"r\xfes/.epr-meta/gamma.stations.md",
        &stations("gamma", 1, ""),
    );
    repo.write_bytes(
        b"r\xffs/.epr-meta/gamma.stations.md",
        &stations("gamma", 1, ""),
    );
    let tip = repo.commit("two files, one under 0xfe and one under 0xff");
    let report = repo.check(&base, &tip);
    let paths: Vec<&str> = report.refusals.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "r\\xfes/.epr-meta/gamma.stations.md",
            "r\\xffs/.epr-meta/gamma.stations.md"
        ],
        "{}",
        report.render()
    );
    assert_eq!(numbers(&report), vec![1]);
}

/// Plans whose paths are not UTF-8 are refused under 1, never merged: the plan reader is keyed
/// by path, and a lossy decode would read both directories as U+FFFD and let one plan replace the
/// other, dropping a declared station out of refusal 10.
#[test]
fn refusal_1_plans_whose_paths_are_not_utf8_are_refused_never_merged() {
    let repo = Repo::new();
    repo.write(
        ".claude/epr-meta/recipes.yaml",
        &RECIPES.replace("genesis/docs/superpowers/plans/*.md", "plans/*/p.md"),
    );
    repo.write_bytes(
        b"plans/r\xfes/p.md",
        "---\nserves: [alpha]\n---\n\n- [ ] **A — the first**\n",
    );
    repo.write_bytes(
        b"plans/r\xffs/p.md",
        "---\nserves: [alpha]\n---\n\n- [ ] **B — the second**\n",
    );
    let base = repo.commit("two plans for alpha, under 0xfe and 0xff");
    repo.write(ALPHA, &stations("alpha", 1, &st("C")));
    let tip = repo.commit("alpha's file loads for the first time");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![1], "{}", report.render());
    let paths: Vec<&str> = report.refusals.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(
        paths,
        vec!["plans/r\\xfes/p.md", "plans/r\\xffs/p.md"],
        "{}",
        report.render()
    );
    assert!(report.refusals.iter().all(|r| r.cure == "rename it"));
}

/// An atom removed under a path that is not UTF-8 is a path the check must read.
#[test]
fn refusal_1_an_atom_removed_under_a_path_that_is_not_utf8() {
    let repo = Repo::new();
    repo.write_bytes(b"r\xffs/.epr-meta/gamma.habit.md", &atom("gamma"));
    let base = repo.commit("an atom under 0xff");
    std::fs::remove_file(repo.root.join(
        <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(
            b"r\xffs/.epr-meta/gamma.habit.md",
        ),
    ))
    .unwrap();
    let tip = repo.commit("removed");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![1], "{}", report.render());
    assert_eq!(report.refusals[0].path, "r\\xffs/.epr-meta/gamma.habit.md");
}

/// Paths are read NUL-delimited: a path git would quote (a tab in a directory name) is read.
#[test]
fn a_stations_file_under_a_directory_whose_name_holds_a_tab_is_read() {
    let repo = Repo::new();
    let file = "t\tab/.epr-meta/gamma.stations.md";
    repo.write("t\tab/.epr-meta/gamma.habit.md", &atom("gamma"));
    repo.write(file, &stations("gamma", 1, &st("A")));
    let base = repo.commit("gamma, under a directory with a tab");
    repo.write(file, &stations("gamma", 2, ""));
    let tip = repo.commit("A dropped without a word");
    let report = repo.check(&base, &tip);
    assert_eq!(report.judged, vec![tip.clone()]);
    assert_eq!(numbers(&report), vec![4], "{}", report.render());
    assert_eq!(report.refusals[0].path, file);
}

/// D2: two files for one habit in one tree cannot both declare it.
#[test]
fn d2_two_stations_files_for_one_habit_are_refused_under_1() {
    let repo = Repo::new();
    repo.write("c/.epr-meta/alpha.habit.md", &atom("alpha"));
    repo.write(ALPHA, &stations("alpha", 1, ""));
    let base = repo.commit("one file");
    repo.write("c/.epr-meta/alpha.stations.md", &stations("alpha", 1, ""));
    let tip = repo.commit("a second file");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![1]);
    assert!(report.refusals[0].message.contains("two stations files"));
}

// ---------------------------------------------------------------------------------------------
// 2. `version` below the highest an earlier revision gave
// ---------------------------------------------------------------------------------------------

#[test]
fn refusal_2_a_version_below_one_given_before_the_parent() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 5, &st("Probe")));
    repo.commit("version 5");
    // Before the check existed: lowered with the structure unchanged.
    repo.write(ALPHA, &stations("alpha", 4, &st("Probe")));
    let base = repo.commit("version 4");
    repo.write(
        ALPHA,
        &stations("alpha", 4, "- **Probe** — the probe is reworded.\n\n"),
    );
    let tip = repo.commit("reword at 4");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![2], "{}", report.render());
    assert_eq!(report.refusals[0].line, Some(4), "D7: at the version line");
    assert!(report.refusals[0].message.contains("lower than 5"));
}

#[test]
fn refusal_2_passing_beside_it() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 5, &st("Probe")));
    let base = repo.commit("version 5");
    repo.write(
        ALPHA,
        &stations("alpha", 5, "- **Probe** — the probe is reworded.\n\n"),
    );
    let tip = repo.commit("reword at 5");
    passes(&repo.check(&base, &tip));
}

// ---------------------------------------------------------------------------------------------
// 3. Structure moved and `version` not higher
// ---------------------------------------------------------------------------------------------

#[test]
fn refusal_3_a_structure_change_without_a_higher_version() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("Probe")));
    let base = repo.commit("one station");
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            1,
            &format!("{}{}", st("Probe"), st_after("Window", "Probe")),
        ),
    );
    let tip = repo.commit("a second station at the same version");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![3]);
    assert!(report.refusals[0].cure.contains("raise `version` to 2"));
}

#[test]
fn refusal_3_passing_beside_it() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("Probe")));
    let base = repo.commit("one station");
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            2,
            &format!("{}{}", st("Probe"), st_after("Window", "Probe")),
        ),
    );
    let tip = repo.commit("a second station at version 2");
    passes(&repo.check(&base, &tip));
}

#[test]
fn moving_a_station_within_the_file_is_no_structure_change() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("A"), st("B"))),
    );
    let base = repo.commit("A then B");
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("B"), st("A"))),
    );
    let tip = repo.commit("B then A");
    passes(&repo.check(&base, &tip));
}

// ---------------------------------------------------------------------------------------------
// 4. A live name gone without a word
// ---------------------------------------------------------------------------------------------

#[test]
fn refusal_4_a_name_dropped_without_a_reason() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("A"), st("B"))),
    );
    let base = repo.commit("A and B");
    repo.write(ALPHA, &stations("alpha", 2, &st("A")));
    let tip = repo.commit("B dropped");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![4]);
    assert!(report.refusals[0].message.contains("`B`"));
}

#[test]
fn refusal_4_passing_beside_it_retired_with_a_reason() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("A"), st("B"))),
    );
    let base = repo.commit("A and B");
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            2,
            &format!("{}{}", st("A"), retired(&[("B", "done elsewhere")])),
        ),
    );
    let tip = repo.commit("B retired");
    passes(&repo.check(&base, &tip));
}

#[test]
fn a_rename_by_a_new_name_with_was_in_one_revision_passes() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("Hold")));
    let base = repo.commit("Hold");
    repo.write(ALPHA, &stations("alpha", 2, &st_was("Window", "Hold")));
    let tip = repo.commit("Hold renamed to Window");
    passes(&repo.check(&base, &tip));
}

#[test]
fn moving_a_station_to_another_habit_in_one_revision_passes() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("A"), st("P"))),
    );
    let base = repo.commit("alpha has P");
    repo.write(ALPHA, &stations("alpha", 2, &st("A")));
    repo.write(BETA, &stations("beta", 1, &st_was("P", "alpha/P")));
    let tip = repo.commit("P moves to beta");
    passes(&repo.check(&base, &tip));
}

// ---------------------------------------------------------------------------------------------
// 5. A name an earlier revision removed or retired, live again
// ---------------------------------------------------------------------------------------------

#[test]
fn refusal_5_renaming_back_to_a_name_removed_before_the_parent() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("P")));
    repo.commit("P");
    repo.write(ALPHA, &stations("alpha", 2, &st_was("X", "P")));
    let base = repo.commit("P renamed to X");
    repo.write(ALPHA, &stations("alpha", 3, &st_was("P", "X")));
    let tip = repo.commit("X renamed back to P");
    let report = repo.check(&base, &tip);
    // P is not born here (its name first appeared earlier), so its `Was: X` does not carry X,
    // and 4 refuses X as well.
    assert_eq!(numbers(&report), vec![4, 5], "{}", report.render());
    let five = report.refusals.iter().find(|r| r.refusal == 5).unwrap();
    assert_eq!(five.line, Some(7), "at P's station line");
}

#[test]
fn refusal_5_passing_beside_it() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("P")));
    repo.commit("P");
    repo.write(ALPHA, &stations("alpha", 2, &st_was("X", "P")));
    let base = repo.commit("P renamed to X");
    repo.write(ALPHA, &stations("alpha", 3, &st_was("Y", "X")));
    let tip = repo.commit("X renamed to Y");
    passes(&repo.check(&base, &tip));
}

/// D4: a name first written under `## Retired` was had and retired.
#[test]
fn d4_a_name_born_retired_cannot_come_back_live() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &retired(&[("Old", "never built")])),
    );
    let base = repo.commit("Old born retired");
    repo.write(ALPHA, &stations("alpha", 2, &st("Old")));
    let tip = repo.commit("Old brought back");
    let report = repo.check(&base, &tip);
    // 5 for the name, 8 for the retired entry removed.
    assert_eq!(numbers(&report), vec![5, 8], "{}", report.render());
}

// ---------------------------------------------------------------------------------------------
// 6. `Was:` of a live station changed
// ---------------------------------------------------------------------------------------------

#[test]
fn refusal_6_was_trimmed_on_a_live_station() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("P")));
    repo.commit("P");
    repo.write(ALPHA, &stations("alpha", 2, &st_was("X", "P")));
    let base = repo.commit("X carries P");
    repo.write(ALPHA, &stations("alpha", 2, &st("X")));
    let tip = repo.commit("Was trimmed");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![6]);
}

#[test]
fn refusal_6_passing_beside_it_reordered_entries_are_the_same_set() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("P"), st("Q"))),
    );
    repo.commit("P and Q");
    repo.write(ALPHA, &stations("alpha", 2, &st_was("X", "P, Q")));
    let base = repo.commit("X carries P and Q");
    repo.write(ALPHA, &stations("alpha", 2, &st_was("X", "Q, P")));
    let tip = repo.commit("Was reordered");
    passes(&repo.check(&base, &tip));
}

// ---------------------------------------------------------------------------------------------
// 7. A born station's `Was:` names nothing ever live
// ---------------------------------------------------------------------------------------------

#[test]
fn refusal_7_was_names_no_station_ever_declared_live() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    let base = repo.commit("A");
    repo.write(
        ALPHA,
        &stations("alpha", 2, &format!("{}{}", st("A"), st_was("Z", "Nope"))),
    );
    let tip = repo.commit("Z descends from nothing");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![7]);
    assert!(report.refusals[0].message.contains("`Nope`"));
}

#[test]
fn refusal_7_passing_beside_it_a_station_live_before_the_parent() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("A"), st("P"))),
    );
    repo.commit("A and P");
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            2,
            &format!("{}{}", st("A"), retired(&[("P", "paused")])),
        ),
    );
    let base = repo.commit("P retired");
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            3,
            &format!(
                "{}{}{}",
                st("A"),
                st_was("P2", "P"),
                retired(&[("P", "paused")])
            ),
        ),
    );
    let tip = repo.commit("P2 declared from the retired P");
    passes(&repo.check(&base, &tip));
}

#[test]
fn refusal_7_names_another_habit_that_never_had_it() {
    let repo = Repo::new();
    repo.write(BETA, &stations("beta", 1, &st("Q")));
    let base = repo.commit("beta has Q");
    repo.write(ALPHA, &stations("alpha", 1, &st_was("Z", "beta/R")));
    let tip = repo.commit("Z claims beta/R");
    assert_eq!(numbers(&repo.check(&base, &tip)), vec![7]);
}

// ---------------------------------------------------------------------------------------------
// 8. A retired entry removed
// ---------------------------------------------------------------------------------------------

#[test]
fn refusal_8_a_retired_entry_removed() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            1,
            &format!("{}{}", st("A"), retired(&[("Old", "done")])),
        ),
    );
    let base = repo.commit("Old retired");
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    let tip = repo.commit("Old dropped from the list");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![8]);
}

#[test]
fn refusal_8_passing_beside_it_the_reason_edited() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            1,
            &format!("{}{}", st("A"), retired(&[("Old", "done")])),
        ),
    );
    let base = repo.commit("Old retired");
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            1,
            &format!(
                "{}{}",
                st("A"),
                retired(&[("Old", "done in the forge's settings")])
            ),
        ),
    );
    let tip = repo.commit("reason edited");
    passes(&repo.check(&base, &tip));
}

// ---------------------------------------------------------------------------------------------
// 9. A stations file removed while its atom remains
// ---------------------------------------------------------------------------------------------

#[test]
fn refusal_9_the_file_removed_while_the_atom_remains() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, ""));
    let base = repo.commit("an empty file");
    repo.remove(ALPHA);
    let tip = repo.commit("file removed");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![9]);
    assert_eq!(report.refusals[0].path, ALPHA);
}

#[test]
fn refusal_9_passing_beside_it_the_file_moves_with_its_atom() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, ""));
    let base = repo.commit("an empty file");
    repo.rename(ALPHA, "q/.epr-meta/alpha.stations.md");
    repo.rename(ALPHA_ATOM, "q/.epr-meta/alpha.habit.md");
    let tip = repo.commit("both move");
    passes(&repo.check(&base, &tip));
}

// ---------------------------------------------------------------------------------------------
// Removing a habit: its atom and its stations file together are judged by 4 and not 8
// ---------------------------------------------------------------------------------------------

#[test]
fn removing_a_habit_whose_stations_were_all_retired_earlier_passes() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    repo.commit("A");
    repo.write(
        ALPHA,
        &stations("alpha", 2, &retired(&[("A", "the habit is done")])),
    );
    let base = repo.commit("A retired");
    repo.remove(ALPHA);
    repo.remove(ALPHA_ATOM);
    let tip = repo.commit("the habit removed");
    let report = repo.check(&base, &tip);
    assert_eq!(report.judged, vec![tip]);
    passes(&report);
}

#[test]
fn removing_a_habit_with_a_live_station_not_carried_is_refused_under_4_only() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            1,
            &format!("{}{}", st("A"), retired(&[("R", "folded into A")])),
        ),
    );
    let base = repo.commit("A live, R retired");
    repo.remove(ALPHA);
    repo.remove(ALPHA_ATOM);
    let tip = repo.commit("the habit removed");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![4], "{}", report.render());
    assert_eq!(report.refusals.len(), 1);
    assert!(report.refusals[0].message.contains("`A`"));
    assert_eq!(report.refusals[0].path, ALPHA);
}

#[test]
fn removing_a_habit_whose_live_stations_are_carried_into_another_habit_passes() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            1,
            &format!(
                "{}{}{}",
                st("A"),
                st("B"),
                retired(&[("R", "folded into A")])
            ),
        ),
    );
    let base = repo.commit("A and B live");
    repo.remove(ALPHA);
    repo.remove(ALPHA_ATOM);
    repo.write(
        BETA,
        &stations(
            "beta",
            1,
            &format!("{}{}", st_was("A2", "alpha/A"), st_was("B2", "alpha/B")),
        ),
    );
    let tip = repo.commit("alpha removed, its stations carried into beta");
    passes(&repo.check(&base, &tip));
}

#[test]
fn a_removed_habit_whose_file_returns_still_answers_to_2_and_5() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 2, &st("A")));
    repo.commit("A at 2");
    repo.write(
        ALPHA,
        &stations("alpha", 3, &retired(&[("A", "the habit is done")])),
    );
    repo.commit("A retired");
    repo.remove(ALPHA);
    repo.remove(ALPHA_ATOM);
    let base = repo.commit("the habit removed");
    repo.write(ALPHA_ATOM, &atom("alpha"));
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    let tip = repo.commit("the habit returns, A live again at 1");
    assert_eq!(numbers(&repo.check(&base, &tip)), vec![2, 5]);
}

/// D8: a file removed after its atom left in an earlier revision is judged as the habit's removal.
#[test]
fn d8_a_file_removed_after_its_atom_is_judged_by_4_only() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            1,
            &format!("{}{}", st("A"), retired(&[("R", "folded into A")])),
        ),
    );
    repo.commit("A live, R retired");
    repo.remove(ALPHA_ATOM);
    let base = repo.commit("the atom removed first (refused under 1 there)");
    repo.remove(ALPHA);
    let tip = repo.commit("then the file");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![4], "{}", report.render());
    assert_eq!(report.refusals.len(), 1);
}

// ---------------------------------------------------------------------------------------------
// 10. A new file leaves out a plan-declared station
// ---------------------------------------------------------------------------------------------

const PLAN: &str = "genesis/docs/superpowers/plans/p.md";
const HELD_PLAN: &str = "genesis/docs/superpowers/held/plans/h.md";

fn plan_repo() -> (Repo, String) {
    let repo = Repo::new();
    repo.write(".claude/epr-meta/recipes.yaml", RECIPES);
    repo.write(
        PLAN,
        "---\nserves: [alpha]\n---\n\n# Plan\n\n- [ ] **S — the plan's station**\n\n\
         - [ ] **D — declared twice**\n\n- [ ] **D — declared twice again**\n",
    );
    repo.write(
        HELD_PLAN,
        "---\nserves: [alpha]\n---\n\n# Held\n\n- [ ] **H — a held station**\n",
    );
    let base = repo.commit("plans");
    (repo, base)
}

#[test]
fn refusal_10_a_new_file_leaves_out_a_plan_declared_station() {
    let (repo, base) = plan_repo();
    repo.write(ALPHA, &stations("alpha", 1, &st("H")));
    let tip = repo.commit("file without S");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![10], "{}", report.render());
    assert_eq!(
        report.refusals.len(),
        1,
        "D is declared twice and not required"
    );
    assert!(report.refusals[0].message.contains("`S`"));
}

#[test]
fn refusal_10_a_held_plan_station_counts() {
    let (repo, base) = plan_repo();
    repo.write(ALPHA, &stations("alpha", 1, &st("S")));
    let tip = repo.commit("file without H");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![10], "{}", report.render());
    assert!(report.refusals[0].message.contains("`H`"));
}

#[test]
fn refusal_10_passing_beside_it_live_or_retired() {
    let (repo, base) = plan_repo();
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            1,
            &format!("{}{}", st("H"), retired(&[("S", "folded into H")])),
        ),
    );
    let tip = repo.commit("H live, S retired");
    passes(&repo.check(&base, &tip));
}

#[test]
fn refusal_10_reads_the_parent_tree_not_the_revision() {
    let (repo, base) = plan_repo();
    // The plan line goes in the same revision that creates the file: the parent still declares S.
    repo.write(
        PLAN,
        "---\nserves: [alpha]\n---\n\n# Plan\n\n- [ ] **D — declared twice**\n\n\
         - [ ] **D — declared twice again**\n",
    );
    repo.write(ALPHA, &stations("alpha", 1, &st("H")));
    let tip = repo.commit("file and plan edit together");
    assert_eq!(numbers(&repo.check(&base, &tip)), vec![10]);
}

/// D6: no recipe registry in the parent's tree means no plan-declared station.
#[test]
fn d6_no_registry_in_the_parent_declares_no_plan_station() {
    let repo = Repo::new();
    repo.write(
        PLAN,
        "---\nserves: [alpha]\n---\n\n- [ ] **S — a station**\n",
    );
    let base = repo.commit("a plan with no registry");
    repo.write(ALPHA, &stations("alpha", 1, ""));
    let tip = repo.commit("file");
    passes(&repo.check(&base, &tip));
}

// ---------------------------------------------------------------------------------------------
// History
// ---------------------------------------------------------------------------------------------

/// D1: a revision whose file does not parse is passed over; the next is compared with the last
/// revision that parsed.
#[test]
fn d1_an_unparsed_revision_before_the_range_is_passed_over() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("A"), st("B"))),
    );
    repo.commit("A and B");
    repo.write(ALPHA, "no frontmatter\n");
    let base = repo.commit("broken before the check");
    repo.write(ALPHA, &stations("alpha", 2, &st("A")));
    let tip = repo.commit("repaired, without B");
    assert_eq!(numbers(&repo.check(&base, &tip)), vec![4]);
}

/// D1, the review's history: the repair is compared with `A,B@1`, the last declaration that
/// loaded, and not with the unparsed parent; B is unaccounted for.
#[test]
fn d1_a_repair_after_an_unparsed_parent_is_compared_with_the_last_that_loaded() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("A"), st("B"))),
    );
    repo.commit("A and B at 1");
    repo.write(ALPHA, "no frontmatter\n");
    let base = repo.commit("unparsed");
    repo.write(ALPHA, &stations("alpha", 2, &st_was("C", "alpha/A")));
    let tip = repo.commit("C at 2, Was: A");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![4], "{}", report.render());
    assert!(report.refusals[0].message.contains("`B`"));
}

/// D1: refusal 8 reads the last declaration that loaded.
#[test]
fn d1_refusal_8_reads_the_last_declaration_that_loaded() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations(
            "alpha",
            1,
            &format!("{}{}", st("A"), retired(&[("R", "folded into A")])),
        ),
    );
    repo.commit("A live, R retired");
    repo.write(ALPHA, "no frontmatter\n");
    let base = repo.commit("unparsed");
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    let tip = repo.commit("repaired without R");
    assert_eq!(numbers(&repo.check(&base, &tip)), vec![8]);
}

/// D1: refusal 9 reads the actual tree: an unparsed file removed while its atom remains.
#[test]
fn d1_refusal_9_reads_the_actual_tree() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, ""));
    repo.commit("an empty file");
    repo.write(ALPHA, "no frontmatter\n");
    let base = repo.commit("unparsed");
    repo.remove(ALPHA);
    let tip = repo.commit("removed, the atom stays");
    assert_eq!(numbers(&repo.check(&base, &tip)), vec![9]);
}

/// A plan in the parent's tree declaring `A` and `B` for habit alpha.
fn plan_a_b_repo() -> Repo {
    let repo = Repo::new();
    repo.write(".claude/epr-meta/recipes.yaml", RECIPES);
    repo.write(
        PLAN,
        "---\nserves: [alpha]\n---\n\n# Plan\n\n- [ ] **A — the first**\n\n- [ ] **B — the second**\n",
    );
    repo.commit("a plan declaring A and B");
    repo
}

/// Refusal 10 judges the first revision at which the file loads: a file created unable to load
/// is judged at its repair, against the plans of the repair's parent tree.
#[test]
fn refusal_10_a_file_created_unable_to_load_is_judged_at_its_repair() {
    let repo = plan_a_b_repo();
    repo.write(ALPHA, "no frontmatter\n");
    let base = repo.commit("created unable to load (refused under 1 there)");
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    let tip = repo.commit("repaired, declaring only A");
    let report = repo.check(&base, &tip);
    assert_eq!(numbers(&report), vec![10], "{}", report.render());
    assert_eq!(report.refusals.len(), 1);
    assert!(report.refusals[0].message.contains("`B`"));
    assert!(report.refusals[0].message.contains("first at which"));
}

#[test]
fn refusal_10_passing_beside_it_the_repair_declares_every_plan_station() {
    let repo = plan_a_b_repo();
    repo.write(ALPHA, "no frontmatter\n");
    let base = repo.commit("created unable to load");
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("A"), st("B"))),
    );
    let tip = repo.commit("repaired, declaring A and B");
    passes(&repo.check(&base, &tip));
}

#[test]
fn every_revision_in_the_range_is_judged_against_its_own_parent() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    let base = repo.commit("A");
    repo.write(
        ALPHA,
        &stations("alpha", 2, &format!("{}{}", st("A"), st("B"))),
    );
    let middle = repo.commit("B added");
    repo.write(ALPHA, &stations("alpha", 3, &st("A")));
    let tip = repo.commit("B dropped");
    let report = repo.check(&base, &tip);
    assert_eq!(report.judged.len(), 2);
    assert_eq!(numbers(&report), vec![4]);
    assert_eq!(report.refusals[0].revision, tip);
    assert_ne!(report.refusals[0].revision, middle);
}

#[test]
fn a_history_cut_short_refuses() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    repo.commit("A");
    repo.write("README.md", "x\n");
    repo.commit("unrelated");
    repo.write(ALPHA, &stations("alpha", 1, "- **A** — reworded.\n\n"));
    repo.commit("A reworded");
    let shallow = repo.dir.path().join("shallow");
    let source = format!("file://{}", repo.root.display());
    git(
        repo.dir.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "2",
            &source,
            shallow.to_str().unwrap(),
        ],
    );
    let report = station_check::check(&shallow, "HEAD~1..HEAD").expect("the check runs");
    assert!(report.refused());
    assert!(report.cut_short.is_some());
    assert!(
        report.render().contains("history cut short"),
        "{}",
        report.render()
    );
}

/// D5: a cut-short history with nothing to judge in the range passes.
#[test]
fn d5_a_history_cut_short_with_nothing_to_judge_passes() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    repo.commit("A");
    repo.write("README.md", "x\n");
    repo.commit("unrelated");
    repo.write("README.md", "y\n");
    repo.commit("unrelated again");
    let shallow = repo.dir.path().join("shallow");
    let source = format!("file://{}", repo.root.display());
    git(
        repo.dir.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "2",
            &source,
            shallow.to_str().unwrap(),
        ],
    );
    passes(&station_check::check(&shallow, "HEAD~1..HEAD").expect("the check runs"));
}

// ---------------------------------------------------------------------------------------------
// The verb
// ---------------------------------------------------------------------------------------------

fn epr(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(args)
        .arg("--root")
        .arg(root)
        .current_dir(root)
        .output()
        .expect("epr runs")
}

#[test]
fn the_verb_prints_one_line_per_refusal_and_exits_3() {
    let repo = Repo::new();
    repo.write(
        ALPHA,
        &stations("alpha", 1, &format!("{}{}", st("A"), st("B"))),
    );
    let base = repo.commit("A and B");
    repo.write(ALPHA, &stations("alpha", 1, ""));
    let tip = repo.commit("A and B dropped");
    let out = epr(
        &repo.root,
        &["flow", "station", "check", &format!("{base}..{tip}")],
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(i32::from(EXIT_REFUSED)), "{stdout}");
    let lines: Vec<&str> = stdout.lines().collect();
    // 3 (the structure lost two stations at version 1) and 4 for each name.
    assert_eq!(lines.len(), 3, "{stdout}");
    let sha12 = &tip[..12];
    for line in &lines {
        assert!(line.starts_with(&format!("{sha12} {ALPHA}")), "{line}");
        assert!(line.contains(": refusal "), "{line}");
    }
}

#[test]
fn the_verb_exits_0_when_nothing_is_refused() {
    let repo = Repo::new();
    let base = repo.commit("empty");
    repo.write(ALPHA, &stations("alpha", 1, &st("A")));
    let tip = repo.commit("A");
    let out = epr(
        &repo.root,
        &["flow", "station", "check", &format!("{base}..{tip}")],
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    assert!(stdout.contains("nothing refused"), "{stdout}");
}

#[test]
fn a_v2_upgrade_needs_a_higher_process_version_but_another_binding_does_not() {
    let repo = Repo::new();
    repo.write(ALPHA, &stations("alpha", 1, &st("P")));
    let base = repo.commit("v1");
    let linked = |version, targets: &str| {
        stations(
            "alpha",
            version,
            &format!("{}  Satisfies: {targets}\n", st("P")),
        )
        .replace("stations-version: 1", "stations-version: 2")
    };
    repo.write(ALPHA, &linked(1, "backlog:work"));
    let bad = repo.commit("v2 without version bump");
    assert_eq!(numbers(&repo.check(&base, &bad)), vec![3]);
    repo.write(ALPHA, &linked(2, "backlog:work"));
    let bumped = repo.commit("raise process version");
    repo.write(ALPHA, &linked(2, "backlog:work, backlog:work/row-1"));
    let tip = repo.commit("another link, same process");
    passes(&repo.check(&bumped, &tip));
}
