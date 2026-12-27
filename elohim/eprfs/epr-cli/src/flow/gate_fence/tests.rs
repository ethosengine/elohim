use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

use serde_json::json;
use tempfile::TempDir;

use super::*;

/// The published table. Its own gate runs these tests when it changes.
const PUBLISHED: &str =
    include_str!("../../../../../../genesis/orchestrator/gate-fence-scope.json");
const RUNNER: &str = "genesis/orchestrator/gate-runner.mjs";
const RECIPE: &str = "genesis/orchestrator/gate-steps.sh";
const VERIFIER: &str = "elohim/epr/src/signature.rs";
const GRANT: &str = "elohim/eprfs/epr-cli/src/flow/carry/admit.rs";
const CROSSING: &str = "elohim/eprfs/eprfs-peer/src/lib.rs";
const CID: &str = "bafyreader";

/// A repository whose first commit is the destination, and is checked out.
struct World {
    dir: TempDir,
    tip: String,
}

impl World {
    fn new() -> Self {
        Self::with(PUBLISHED)
    }

    fn with(table: &str) -> Self {
        let mut world = Self {
            dir: TempDir::new().unwrap(),
            tip: String::new(),
        };
        world.git(&["init", "-q"]);
        for path in [
            RUNNER,
            RECIPE,
            VERIFIER,
            GRANT,
            CROSSING,
            ".husky/pre-push",
            "src/a.rs",
        ] {
            world.write(path, "published\n");
        }
        world.write(".gitignore", "*.tmp.mjs\nignored/\n");
        if !table.is_empty() {
            world.write(TABLE, table);
        }
        world.tip = world.commit();
        world
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    fn write(&self, path: &str, bytes: &str) {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn git(&self, args: &[&str]) -> String {
        self.git_at("2020-01-01T00:00:00Z", args)
    }

    /// Git here at that time, whatever the caller of the tests tells Git to use.
    fn git_at(&self, time: &str, args: &[&str]) -> String {
        self.git_with(&[], time, args)
    }

    fn git_with(&self, env: &[(&str, &str)], time: &str, args: &[&str]) -> String {
        let mut command = build_command("git", args, self.dir.path(), &[]);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                command.env_remove(name);
            }
        }
        for who in ["AUTHOR", "COMMITTER"] {
            command
                .env(format!("GIT_{who}_DATE"), time)
                .env(format!("GIT_{who}_NAME"), "t")
                .env(format!("GIT_{who}_EMAIL"), "t@example.invalid");
        }
        let output = command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .envs(env.iter().copied())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            text(&output.stderr)
        );
        text(&output.stdout).trim().to_string()
    }

    fn commit(&self) -> String {
        self.git(&["add", "-A"]);
        self.commit_index()
    }

    fn commit_index(&self) -> String {
        self.git(&["commit", "-qm", "x", "--allow-empty", "--no-verify"]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn try_ask(&self, tip: &str, candidate: &str, reader: &str) -> Result<Value, String> {
        let finding = question(tip, candidate, reader)
            .unwrap()
            .answer(self.dir.path())?;
        Ok(serde_json::to_value(finding).unwrap())
    }

    /// The answer about `candidate`, read by an epr that the destination holds.
    fn ask(&self, candidate: &str) -> Value {
        self.try_ask(&self.tip, candidate, &self.tip).unwrap()
    }
}

fn question(tip: &str, candidate: &str, reader: &str) -> Result<Ask, String> {
    parse(&[
        "--candidate",
        candidate,
        "--destination",
        tip,
        "--ref",
        "refs/heads/dev",
        "--reader-commit",
        reader,
        "--reader-cid",
        CID,
    ])
}

fn parse(args: &[&str]) -> Result<Ask, String> {
    Ask::parse(&args.iter().map(ToString::to_string).collect::<Vec<_>>())
}

#[track_caller]
fn whole(answer: &Value, step: &str, why: &str) {
    assert_eq!(answer["answer"], "whole-push", "{answer:#}");
    assert_eq!(answer["step"], step, "{answer:#}");
    assert!(answer["why"].as_str().unwrap().contains(why), "{answer:#}");
}

#[track_caller]
fn unchanged(answer: &Value) {
    assert_eq!(answer["answer"], "judge-unchanged", "{answer:#}");
    assert_eq!(answer["step"], "none");
    assert_eq!(answer["why"], "");
}

#[test]
fn a_push_that_leaves_the_judge_alone_gets_the_whole_object() {
    let world = World::new();
    world.write("src/a.rs", "changed\n");
    world.write(RECIPE, "changed\n");
    let head = world.commit();
    let finding = question(&world.tip, &head, &world.tip)
        .unwrap()
        .answer(world.dir.path())
        .unwrap();
    let blob = world.git(&["rev-parse", &format!("HEAD:{TABLE}")]);
    let tip = &world.tip;
    // One line, with the fields in the order the contract writes them.
    assert_eq!(
        serde_json::to_string(&finding).unwrap(),
        format!(
            "{{\"schema\":\"gate-fence@1\",\"candidate\":\"{head}\",\"destination\":\"{tip}\",\
             \"ref\":\"refs/heads/dev\",\"base\":\"{tip}\",\
             \"table\":{{\"path\":\"{TABLE}\",\"blob\":\"{blob}\",\"version\":2}},\
             \"reader\":{{\"cid\":\"{CID}\",\"commit\":\"{tip}\",\"onDestination\":true}},\
             \"answer\":\"judge-unchanged\",\"step\":\"none\",\"why\":\"\",\"judge\":[],\
             \"verifier\":[],\"grant\":[],\"substrate\":[],\"checkout\":[]}}"
        )
    );
}

#[test]
fn a_directory_below_the_top_asks_about_the_whole_checkout() {
    let world = World::new();
    world.write(RUNNER, "on disk only\n");
    let finding = question(&world.tip, &world.tip, &world.tip)
        .unwrap()
        .answer(&world.path("src"))
        .unwrap();
    assert_eq!(finding.checkout, [RUNNER]);
}

#[test]
fn a_checkout_that_git_places_elsewhere_gets_no_answer() {
    let world = World::new();
    // A clean checkout of the same commit would vouch for the bytes that the gates run here.
    let clean = World::new();
    assert_eq!(clean.tip, world.tip);
    world.write(RUNNER, "on disk only\n");
    let above = world.dir.path().parent().unwrap();
    for place in [clean.dir.path(), above] {
        world.git(&["config", "core.worktree", place.to_str().unwrap()]);
        let error = world.try_ask(&world.tip, &world.tip, &world.tip);
        let error = error.unwrap_err();
        assert!(error.contains("another checkout"), "{error}");
    }
    // Named as itself, it is the checkout.
    let own = world.dir.path().to_str().unwrap();
    world.git(&["config", "core.worktree", own]);
    whole(&world.ask(&world.tip), "checkout", RUNNER);
}

#[test]
fn a_linked_worktree_is_a_checkout_of_its_own() {
    let world = World::new();
    let place = TempDir::new().unwrap();
    let tree = place.path().join("tree");
    world.git(&["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    world.write(RUNNER, "on disk only, and in the other checkout\n");
    let ask = question(&world.tip, &world.tip, &world.tip).unwrap();
    assert_eq!(ask.clone().answer(&tree).unwrap().answer, "judge-unchanged");
    assert_eq!(ask.answer(world.dir.path()).unwrap().checkout, [RUNNER]);
}

#[test]
fn a_changed_added_or_removed_judge_file_is_the_whole_push() {
    let world = World::new();
    world.write(RUNNER, "changed\n");
    let changed = world.ask(&world.commit());
    whole(&changed, "shared-judge", RUNNER);
    assert_eq!(changed["judge"], json!([RUNNER]));

    let world = World::new();
    world.write("genesis/orchestrator/new.mjs", "added\n");
    let added = world.ask(&world.commit());
    whole(&added, "shared-judge", "new.mjs");

    let world = World::new();
    std::fs::remove_file(world.path(RUNNER)).unwrap();
    let removed = world.ask(&world.commit());
    whole(&removed, "shared-judge", RUNNER);
    assert_eq!(removed["checkout"], json!([]));

    // Renamed out of the judge: the old name counts.
    let world = World::new();
    world.git(&["config", "diff.renames", "true"]);
    world.git(&["mv", RUNNER, "src/gate-runner.mjs"]);
    let moved = world.ask(&world.commit());
    whole(&moved, "shared-judge", RUNNER);
    assert_eq!(moved["judge"], json!([RUNNER]));
}

#[test]
fn a_candidate_without_the_destinations_last_judge_is_the_whole_push() {
    let mut world = World::new();
    let old = world.tip.clone();
    for path in [RUNNER, VERIFIER, GRANT, CROSSING] {
        world.write(path, "corrected\n");
    }
    world.tip = world.commit();
    world.git(&["checkout", "-q", "--detach", &old]);
    let ask = |head: &str| {
        let answer = world.try_ask(&world.tip, head, &old).unwrap();
        whole(&answer, "shared-judge", "does not hold the destination's");
        assert_eq!(answer["base"], *old);
        assert_eq!(answer["judge"], json!([RUNNER]));
        assert_eq!(answer["verifier"], json!([VERIFIER]));
        assert_eq!(answer["grant"], json!([GRANT]));
        // The push did not change it, and the JavaScript would not find it there.
        assert_eq!(answer["substrate"], json!([]));
    };
    // The candidate is the destination's own past, and then a branch from there.
    ask(&old);
    world.write("src/a.rs", "changed\n");
    ask(&world.commit());

    // A path that both ranges hold is named once.
    world.write(RUNNER, "changed\n");
    let answer = world.ask(&world.commit());
    whole(&answer, "shared-judge", "the push changes the shared judge");
    assert_eq!(answer["judge"], json!([RUNNER]));

    // Behind the destination in nothing that judges.
    let mut world = World::new();
    let old = world.tip.clone();
    world.write("src/a.rs", "changed\n");
    world.tip = world.commit();
    world.git(&["checkout", "-q", "--detach", &old]);
    unchanged(&world.try_ask(&world.tip, &old, &old).unwrap());
}

#[test]
fn of_two_merge_bases_neither_hides_a_judge_change() {
    for (plain, corrected) in [(2, 3), (3, 2)] {
        let world = World::new();
        let tree = |world: &World| world.git(&["rev-parse", "HEAD^{tree}"]);
        let old = tree(&world);
        world.write(RUNNER, "corrected\n");
        world.commit();
        let new = tree(&world);
        let commit = |tree: &str, day: u8, parents: &[&str]| {
            let mut args = vec!["commit-tree", "-m", "x", tree];
            for parent in parents {
                args.extend(["-p", parent]);
            }
            world.git_at(&format!("2020-01-0{day}T00:00:00Z"), &args)
        };
        let first = commit(&old, 1, &[]);
        let a = commit(&old, plain, &[&first]);
        let b = commit(&new, corrected, &[&first]);
        // The candidate merged the correction and dropped it.
        let candidate = commit(&old, 5, &[&a, &b]);
        let tip = commit(&new, 5, &[&b, &a]);
        let favoured = if plain > corrected { &a } else { &b };
        assert_eq!(&world.git(&["merge-base", &tip, &candidate]), favoured);
        world.git(&["checkout", "-q", "--detach", &candidate]);
        let answer = world.try_ask(&tip, &candidate, &first).unwrap();
        whole(&answer, "shared-judge", RUNNER);
    }
}

#[test]
fn a_package_is_the_judge_wherever_it_lies() {
    for dir in [
        "",
        "genesis/",
        "genesis/orchestrator/",
        "elohim/eprfs/eprfs-peer/",
    ] {
        let world = World::new();
        let package = format!("{dir}node_modules/picomatch/index.js");
        world.write(&package, "module.exports = 1;\n");
        let answer = world.ask(&world.commit());
        whole(&answer, "shared-judge", &package);
        assert_eq!(answer["judge"], json!([package]));
    }
    // The name is a whole part of the path.
    let world = World::new();
    world.write("src/node_modules.rs", "x\n");
    unchanged(&world.ask(&world.commit()));

    // Published once, it is still held against the disk.
    let mut world = World::new();
    world.write("node_modules/picomatch/index.js", "published\n");
    world.tip = world.commit();
    unchanged(&world.ask(&world.tip));
    world.write("node_modules/picomatch/index.js", "on disk only\n");
    whole(&world.ask(&world.tip), "checkout", "picomatch");
}

#[test]
fn nothing_may_stand_before_the_installed_packages() {
    let mut world = World::new();
    world.write(".gitignore", "node_modules/\n");
    world.tip = world.commit();
    // Where the workspace installs them an ignored directory is what is expected.
    for dir in ["", "genesis/orchestrator/"] {
        world.write(&format!("{dir}node_modules/picomatch/index.js"), "x\n");
    }
    unchanged(&world.ask(&world.tip));
    let shadow = world.path("genesis/node_modules");
    world.write("genesis/node_modules/picomatch/index.js", "x\n");
    let answer = world.ask(&world.tip);
    whole(&answer, "checkout", "genesis/node_modules");
    assert_eq!(answer["checkout"], json!(["genesis/node_modules"]));
    std::fs::remove_dir_all(&shadow).unwrap();
    symlink("nowhere", &shadow).unwrap();
    whole(&world.ask(&world.tip), "checkout", "genesis/node_modules");
}

#[test]
fn a_link_or_a_submodule_pin_is_the_judge_whatever_its_name() {
    let world = World::new();
    std::fs::remove_file(world.path("src/a.rs")).unwrap();
    symlink("../justfile", world.path("src/a.rs")).unwrap();
    let link = world.ask(&world.commit());
    whole(&link, "shared-judge", "src/a.rs");

    let world = World::new();
    let pin = format!("160000,{},elohim/brit", world.tip);
    world.write(
        ".gitmodules",
        "[submodule \"b\"]\n path = elohim/brit\n url = ./b\n ignore = all\n",
    );
    world.git(&["config", "submodule.b.ignore", "all"]);
    world.git(&["config", "diff.ignoreSubmodules", "all"]);
    world.git(&["update-index", "--add", "--cacheinfo", &pin]);
    let pinned = world.ask(&world.commit_index());
    whole(&pinned, "shared-judge", "elohim/brit");
    assert_eq!(pinned["judge"], json!(["elohim/brit"]));
}

#[test]
fn verifier_grant_and_crossing_code_are_told_apart() {
    let world = World::new();
    world.write(VERIFIER, "changed\n");
    let verifier = world.ask(&world.commit());
    whole(&verifier, "verifier", VERIFIER);
    assert_eq!(verifier["verifier"], json!([VERIFIER]));

    let world = World::new();
    world.write(GRANT, "changed\n");
    let grant = world.ask(&world.commit());
    whole(&grant, "grant", GRANT);
    assert_eq!(grant["grant"], json!([GRANT]));

    // Crossing code is no judge: the JavaScript asks each row for more.
    let world = World::new();
    world.write(CROSSING, "changed\n");
    let crossing = world.ask(&world.commit());
    unchanged(&crossing);
    assert_eq!(crossing["substrate"], json!([CROSSING]));
}

#[test]
fn a_file_one_gate_runs_is_in_no_list() {
    let world = World::new();
    let test = "genesis/orchestrator/gate-runner.test.mjs";
    for path in [RECIPE, test, "genesis/orchestrator/README.md"] {
        world.write(path, "changed\n");
    }
    let head = world.commit();
    unchanged(&world.ask(&head));
    // Nor is it held against the checkout.
    world.write(RECIPE, "on disk only\n");
    world.write("genesis/orchestrator/other.test.mjs", "on disk only\n");
    unchanged(&world.ask(&head));
}

/// The published table with one change.
fn table(change: impl Fn(&mut Value)) -> String {
    let mut value: Value = serde_json::from_str(PUBLISHED).unwrap();
    change(&mut value);
    value.to_string()
}

#[test]
fn a_table_that_cannot_be_used_is_the_whole_push() {
    let cases = [
        (String::new(), "has no fence table"),
        ("{".into(), "not JSON"),
        (table(|t| t["version"] = json!(1)), "not version 2"),
        (table(|t| t["version"] = json!("2")), "not version 2"),
        (table(|t| t["grant"] = Value::Null), "no list grant.globs"),
        (
            table(|t| t["judge"]["except"] = Value::Null),
            "no list judge.except",
        ),
        (
            table(|t| t["judge"]["globs"] = json!([".husky/**"])),
            "class itself",
        ),
        (
            table(|t| t["perGate"]["globs"] = json!([TABLE])),
            "class itself",
        ),
        (
            table(|t| t["substrate"]["globs"] = json!(["elohim/*/src/**"])),
            "unknown shape",
        ),
        (
            table(|t| t["substrate"]["globs"] = json!([7])),
            "unknown shape",
        ),
        (
            table(|t| t["judge"]["importRoots"] = json!([RUNNER])),
            "importRoots",
        ),
        (
            table(|t| t["judge"]["importRoots"] = json!("x")),
            "importRoots",
        ),
    ];
    for (bytes, why) in cases {
        let world = World::with(&bytes);
        whole(&world.ask(&world.tip), "table", why);
    }
    let world = World::with(&table(|t| t["judge"]["importRoots"] = json!([])));
    unchanged(&world.ask(&world.tip));
}

#[test]
fn only_the_destinations_table_is_read() {
    let world = World::with(&table(|t| t["version"] = json!(1)));
    world.write(TABLE, PUBLISHED);
    let answer = world.ask(&world.commit());
    whole(&answer, "table", "not version 2");
    assert_eq!(answer["table"]["version"], 1);
    assert_eq!(
        answer["table"]["blob"].as_str().unwrap(),
        world.git(&["rev-parse", &format!("{}:{TABLE}", world.tip)])
    );

    let world = World::new();
    std::fs::rename(world.path(TABLE), world.path("src/t")).unwrap();
    symlink("../../src/t", world.path(TABLE)).unwrap();
    let linked = world.commit();
    let answer = world.try_ask(&linked, &linked, &world.tip).unwrap();
    whole(&answer, "table", "no ordinary file");
}

#[test]
fn globs_mean_what_they_mean_in_the_javascript() {
    let covers = |glob: &str, path: &str| Glob::parse(glob).unwrap().covers(path.as_bytes());
    assert!(covers("**", "a"));
    assert!(covers("a/**", "a") && covers("a/**", "a/b/c"));
    assert!(!covers("a/**", "ab/c") && !covers("a/**", "x/a/b"));
    assert!(covers("a/**/*.md", "a/x.md") && covers("a/**/*.md", "a/b/x.md"));
    assert!(covers("a/**/*.md", "a/.md") && covers("a/**/*", "a/x"));
    assert!(!covers("a/**/*.md", "a") && !covers("a/**/*.md", "ab/x.md"));
    assert!(covers("a/b", "a/b") && !covers("a/b", "a/b/c"));
    for unknown in [
        "*", "a/*", "a*/**", "a/*/b", "a/**/b", "**/a", "**/*.md", "a/**/*.*", "a/**/**", "/**",
        "/a", "a//b", "a/", "./a", "a/../b", "",
    ] {
        assert_eq!(Glob::parse(unknown), None, "{unknown}");
    }
}

#[test]
fn replaced_and_grafted_commits_hide_nothing() {
    let world = World::new();
    let innocent = world.commit_index();
    world.git(&["checkout", "-q", "--detach", &world.tip]);
    world.write(RUNNER, "changed\n");
    let head = world.commit();
    world.git(&["replace", &head, &innocent]);
    assert_eq!(
        world.git(&["diff", "--name-only", &world.tip, &head]),
        "",
        "the replaced commit hides the change from a Git that honours it"
    );
    whole(&world.ask(&head), "shared-judge", RUNNER);

    // Grafted, the destination would hold the first of two commits, which changes the judge.
    let world = World::new();
    world.write(RUNNER, "changed\n");
    let first = world.commit();
    world.write("src/a.rs", "changed\n");
    let head = world.commit();
    world.write(".git/info/grafts", &format!("{} {first}\n", world.tip));
    assert_eq!(world.git(&["merge-base", &world.tip, &head]), first);
    let answer = world.ask(&head);
    whole(&answer, "shared-judge", RUNNER);
    assert_eq!(answer["base"], *world.tip);
}

#[test]
fn a_path_that_is_not_utf_8_is_the_whole_push() {
    let world = World::new();
    let name = OsStr::from_bytes(b"src/\xff.rs");
    std::fs::write(world.dir.path().join(name), "x").unwrap();
    whole(&world.ask(&world.commit()), "destination", "not UTF-8");
}

#[test]
fn a_range_is_whole_or_it_is_refused() {
    let id = "1".repeat(40);
    let record = |old: &str, new: &str, kind: &str, path: &str| {
        format!(":{old} {new} {id} {id} {kind}\0{path}\0")
    };
    let good = record("100644", "100755", "M", "a");
    let read = parse_range(good.as_bytes()).unwrap();
    assert_eq!(
        read,
        [Change {
            path: "a".into(),
            plain: true
        }]
    );
    assert_eq!(parse_range(b"").unwrap(), []);
    let refused = |raw: &str, why: &str| {
        let error = parse_range(raw.as_bytes()).unwrap_err();
        assert!(error.contains(why), "{raw:?}: {error}");
    };
    refused(&format!("{good}{good}"), "twice");
    refused(&format!("{good}:100644"), "cut");
    refused(&good[..good.len() - 1], "cut");
    refused(&good[..good.len() - 2], "cut");
    refused(&good.replace(&id, "11"), "malformed");
    refused(&good.replace(&id, &id.replace('1', "g")), "malformed");
    refused(&record("100644", "100644", "R100", "a"), "malformed");
    refused(&record("000000", "100644", "M", "a"), "malformed");
    refused(&record("100644", "100644", "A", "a"), "malformed");
    refused(&record("100644", "100644", "D", "a"), "malformed");
    refused(&record("100644", "777777", "M", "a"), "malformed");
    refused(&record("100644", "100644", "M", ""), "malformed");
    for (old, new, kind) in [
        ("120000", "120000", "M"),
        ("100644", "120000", "T"),
        ("160000", "000000", "D"),
        ("100664", "100644", "M"),
    ] {
        let raw = record(old, new, kind, "a");
        assert!(!parse_range(raw.as_bytes()).unwrap()[0].plain, "{raw:?}");
    }
}

#[test]
fn a_reader_built_off_the_destination_is_the_whole_push() {
    let world = World::new();
    world.write("src/a.rs", "changed\n");
    let head = world.commit();
    let own = world.try_ask(&world.tip, &head, &head).unwrap();
    whole(&own, "reader", &head);
    assert_eq!(own["reader"]["onDestination"], false);
    let absent = world.try_ask(&world.tip, &head, &"1".repeat(40)).unwrap();
    whole(&absent, "reader", "not known to be");
    // An older release that the destination holds is one of its own.
    let older = world.try_ask(&head, &head, &world.tip).unwrap();
    unchanged(&older);
}

#[test]
fn a_judge_file_that_differs_on_disk_alone_is_the_whole_push() {
    let world = World::new();
    world.write(RUNNER, "on disk only\n");
    let answer = world.ask(&world.tip);
    whole(&answer, "checkout", RUNNER);
    assert_eq!(answer["checkout"], json!([RUNNER]));

    for hide in ["--assume-unchanged", "--skip-worktree"] {
        let world = World::new();
        world.git(&["update-index", hide, RUNNER]);
        world.write(RUNNER, "on disk only\n");
        assert_eq!(world.git(&["status", "--porcelain"]), "");
        whole(&world.ask(&world.tip), "checkout", RUNNER);
    }

    let world = World::new();
    std::fs::remove_file(world.path(RUNNER)).unwrap();
    whole(&world.ask(&world.tip), "checkout", RUNNER);
}

#[test]
fn a_filter_cannot_vouch_for_a_judge_file() {
    let world = World::new();
    world.git(&["config", "filter.same.clean", "echo published"]);
    world.write(".git/info/attributes", "*.mjs filter=same\n");
    world.write(RUNNER, "on disk only\n");
    whole(&world.ask(&world.tip), "checkout", RUNNER);
}

#[test]
fn a_judge_file_behind_a_link_is_the_whole_push() {
    let world = World::new();
    std::fs::rename(world.path(RUNNER), world.path("src/same")).unwrap();
    symlink("../../src/same", world.path(RUNNER)).unwrap();
    whole(&world.ask(&world.tip), "checkout", RUNNER);

    // The bytes are the same, but whoever holds the other directory can change them.
    let world = World::new();
    std::fs::rename(world.path(".husky"), world.path("src/same")).unwrap();
    symlink("src/same", world.path(".husky")).unwrap();
    let answer = world.ask(&world.tip);
    whole(&answer, "checkout", "judge: .husky");
    assert_eq!(answer["checkout"], json!([".husky", ".husky/pre-push"]));
    // An ignore file takes the link out of it, and not the file that the candidate holds.
    world.write(".git/info/exclude", ".husky\n");
    whole(&world.ask(&world.tip), "checkout", ".husky/pre-push");
}

#[test]
fn only_an_extra_file_that_git_does_not_ignore_counts() {
    let world = World::new();
    world.write("genesis/orchestrator/a.tmp.mjs", "ignored\n");
    world.write("genesis/orchestrator/ignored/b.mjs", "ignored\n");
    world.write("genesis/orchestrator/notes.txt", "nothing loads it\n");
    world.write("src/c.mjs", "not in the judge\n");
    unchanged(&world.ask(&world.tip));

    for name in ["d.mjs", "d.cjs", "d.js", "d.json", "d.sh"] {
        let world = World::new();
        let extra = format!("genesis/orchestrator/lib/{name}");
        world.write(&extra, "extra\n");
        let answer = world.ask(&world.tip);
        whole(&answer, "checkout", &extra);
        assert_eq!(answer["checkout"], json!([extra]));
        // In the index it is no longer untracked, and still not the candidate's.
        world.git(&["add", "-A"]);
        whole(&world.ask(&world.tip), "checkout", &extra);
        // Only from disk could something load it.
        std::fs::remove_file(world.path(&extra)).unwrap();
        unchanged(&world.ask(&world.tip));
    }

    let world = World::new();
    symlink("nowhere", world.path("genesis/orchestrator/e.mjs")).unwrap();
    whole(&world.ask(&world.tip), "checkout", "e.mjs");
}

#[test]
fn an_extra_link_counts_whatever_its_name() {
    // `node_modules/` in the ignore file names a directory, and a link is none.
    for name in ["node_modules", "lib"] {
        let mut world = World::new();
        world.write(".gitignore", "node_modules/\n");
        world.write("src/packages/picomatch/index.js", "x\n");
        world.tip = world.commit();
        let link = format!("genesis/orchestrator/{name}");
        symlink("../../src/packages", world.path(&link)).unwrap();
        let answer = world.ask(&world.tip);
        whole(&answer, "checkout", &link);
        assert_eq!(answer["checkout"], json!([link]));
    }
    let world = World::new();
    world.write(".git/info/exclude", "lib\n");
    symlink("../../src", world.path("genesis/orchestrator/lib")).unwrap();
    unchanged(&world.ask(&world.tip));
}

#[test]
fn the_index_cannot_hide_an_extra_file() {
    let extra = "genesis/orchestrator/lib/x.mjs";
    for pin in [
        "genesis/orchestrator/lib",
        "genesis/orchestrator",
        "genesis",
    ] {
        let world = World::new();
        world.write(extra, "extra\n");
        world.git(&["rm", "-rq", "--cached", "--ignore-unmatch", pin]);
        let entry = format!("160000,{},{pin}", world.tip);
        world.git(&["update-index", "--add", "--cacheinfo", &entry]);
        let answer = world.ask(&world.tip);
        whole(&answer, "checkout", extra);
        assert_eq!(answer["checkout"], json!([extra]), "{pin}");
    }
}

#[test]
fn names_that_differ_in_case_are_two_names() {
    let world = World::new();
    world.git(&["config", "core.ignorecase", "true"]);
    let extra = "genesis/orchestrator/GATE-RUNNER.mjs";
    world.write(extra, "extra\n");
    whole(&world.ask(&world.tip), "checkout", extra);
    std::fs::remove_file(world.path(extra)).unwrap();
    // The ignore file names `*.tmp.mjs`.
    world.write("genesis/orchestrator/a.TMP.mjs", "extra\n");
    whole(&world.ask(&world.tip), "checkout", "a.TMP.mjs");
}

#[test]
fn a_directory_that_cannot_be_listed_counts() {
    let world = World::new();
    world.write("genesis/orchestrator/lib/x.mjs", "extra\n");
    let lib = world.path("genesis/orchestrator/lib");
    let set = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&lib, mode).unwrap();
    };
    set(0o311);
    let answer = world.ask(&world.tip);
    set(0o755);
    // Root lists it all the same, and then its file is what counts.
    whole(&answer, "checkout", "genesis/orchestrator/lib");

    // One that Git ignores is not even opened.
    world.write(".git/info/exclude", "lib/\n");
    set(0o311);
    let answer = world.ask(&world.tip);
    set(0o755);
    unchanged(&answer);
}

#[test]
fn a_file_that_can_be_named_but_not_looked_at_counts() {
    let world = World::new();
    let extra = "genesis/orchestrator/lib/x.mjs";
    world.write(extra, "extra\n");
    let lib = world.path("genesis/orchestrator/lib");
    let set = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&lib, mode).unwrap();
    };
    set(0o444);
    let answer = world.ask(&world.tip);
    set(0o755);
    whole(&answer, "checkout", extra);
}

#[test]
fn a_judge_directory_behind_a_link_counts_though_the_candidate_has_none() {
    let world = World::with(&table(|t| {
        let globs = t["judge"]["globs"].as_array_mut().unwrap();
        globs.push(json!("tools/judge/**"));
    }));
    unchanged(&world.ask(&world.tip));
    let elsewhere = TempDir::new().unwrap();
    std::fs::create_dir(elsewhere.path().join("judge")).unwrap();
    symlink(elsewhere.path(), world.path("tools")).unwrap();
    whole(&world.ask(&world.tip), "checkout", "tools/judge");
}

#[test]
fn a_judge_that_is_the_whole_tree_leaves_out_gits_own_directory() {
    let world = World::with(&table(|t| t["judge"]["globs"] = json!(["**"])));
    world.write(".git/x.js", "Git's own\n");
    unchanged(&world.ask(&world.tip));
    world.write("src/x.js", "extra\n");
    let answer = world.ask(&world.tip);
    assert_eq!(answer["checkout"], json!(["src/x.js"]));
}

#[test]
fn a_path_from_the_table_is_a_name_and_no_pattern() {
    let world = World::with(&table(|t| {
        let globs = t["judge"]["globs"].as_array_mut().unwrap();
        globs.push(json!(":odd/**"));
    }));
    unchanged(&world.ask(&world.tip));
    world.write(":odd/g.mjs", "extra\n");
    whole(&world.ask(&world.tip), "checkout", ":odd/g.mjs");
    world.write(".git/info/exclude", "g.mjs\n");
    unchanged(&world.ask(&world.tip));
}

#[test]
fn a_monitor_of_the_files_is_not_asked() {
    let world = World::new();
    let monitor = world.path(".git/monitor");
    crate::fork_test::write_executable(&monitor, "#!/bin/sh\ntouch \"$0.asked\"\n");
    world.git(&["config", "core.fsmonitor", monitor.to_str().unwrap()]);
    world.git(&["status"]);
    let asked = world.path(".git/monitor.asked");
    std::fs::remove_file(&asked).unwrap();
    unchanged(&world.ask(&world.tip));
    assert!(!asked.exists());
}

#[test]
fn a_repository_inside_the_judges_directory_counts() {
    let world = World::new();
    let inner = world.path("genesis/orchestrator/inner");
    world.write("genesis/orchestrator/inner/f.mjs", "extra\n");
    world.git(&["init", "-q", inner.to_str().unwrap()]);
    whole(&world.ask(&world.tip), "checkout", "inner/");
}

#[test]
fn a_judge_file_with_an_odd_name_is_read_or_refused() {
    let at = |world: &World, tip: &str| world.try_ask(tip, tip, &world.tip).unwrap();
    let quoted = "\"q\".mjs";
    let world = World::with(&table(|t| {
        t["judge"]["globs"]
            .as_array_mut()
            .unwrap()
            .push(json!(quoted));
    }));
    world.write(quoted, "published\n");
    let head = world.commit();
    unchanged(&at(&world, &head));
    world.write(quoted, "on disk only\n");
    whole(&at(&world, &head), "checkout", "q");

    let world = World::new();
    world.write("genesis/orchestrator/two\nlines.mjs", "published\n");
    let head = world.commit();
    whole(&at(&world, &head), "checkout", "two\\nlines.mjs");

    // Asked about this name, Git reads the file whose name lacks the last byte.
    let world = World::new();
    let returned = format!("{RUNNER}\r");
    world.write(&returned, "published\n");
    let head = world.commit();
    world.write(&returned, "on disk only\n");
    whole(&at(&world, &head), "checkout", "gate-runner.mjs\\r");
}

#[test]
fn a_commit_that_is_not_here_is_the_whole_push() {
    let world = World::new();
    let absent = "1".repeat(40);
    let answer = world.try_ask(&absent, &world.tip, &world.tip).unwrap();
    whole(&answer, "destination", &absent);
    assert_eq!(answer["base"], Value::Null);
    assert_eq!(answer["table"]["blob"], Value::Null);
    assert_eq!(answer["reader"]["onDestination"], false);
    whole(&world.ask(&absent), "destination", &absent);
    let long = "1".repeat(64);
    whole(&world.ask(&long), "destination", &long);
    let tree = world.git(&["rev-parse", "HEAD^{tree}"]);
    whole(&world.ask(&tree), "destination", "no commit");
    // A tag names a commit, and is none: the caller and Git would each mean another object.
    world.git(&["tag", "-am", "x", "v1"]);
    let tag = world.git(&["rev-parse", "v1"]);
    let answer = world.try_ask(&tag, &world.tip, &world.tip).unwrap();
    whole(&answer, "destination", "no commit");

    world.git(&["checkout", "-q", "--orphan", "other"]);
    world.write("src/a.rs", "another first commit\n");
    let other = world.commit();
    whole(&world.ask(&other), "destination", "no common commit");
}

/// Remove the object `name` from the repository.
fn lose(world: &World, name: &str) {
    let id = world.git(&["rev-parse", name]);
    let object = format!(".git/objects/{}/{}", &id[..2], &id[2..]);
    std::fs::remove_file(world.path(&object)).unwrap();
}

#[test]
fn an_absent_commit_is_not_fetched() {
    let forge = World::new();
    forge.write("src/a.rs", "changed\n");
    let there = forge.commit();
    let world = World::new();
    world.git(&[
        "remote",
        "add",
        "origin",
        forge.dir.path().to_str().unwrap(),
    ]);
    world.git(&["config", "remote.origin.promisor", "true"]);
    world.git(&["config", "core.repositoryFormatVersion", "1"]);
    world.git(&["config", "extensions.partialClone", "origin"]);
    whole(&world.ask(&there), "destination", &there);
    // The same question without the guards brings it here.
    assert_eq!(world.git(&["cat-file", "-t", &there]), "commit");
}

#[test]
fn a_commit_graph_does_not_stand_in_for_the_commits() {
    // A Git that doubts its graph finds the lost commit by itself. So both observations below run in
    // a process of their own that tells every Git not to, whatever the caller of the tests set.
    const DOUBT: (&str, &str) = ("GIT_COMMIT_GRAPH_PARANOIA", "false");
    if std::env::var(DOUBT.0).as_deref() != Ok(DOUBT.1) {
        let (_, module) = module_path!().split_once("::").unwrap();
        let name = format!("{module}::a_commit_graph_does_not_stand_in_for_the_commits");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name])
            .env(DOUBT.0, DOUBT.1)
            .output()
            .unwrap();
        let said = text(&output.stdout);
        assert!(
            output.status.success() && said.contains("1 passed"),
            "{said}"
        );
        return;
    }
    let world = World::new();
    let middle = world.commit_index();
    let last = world.commit_index();
    world.git(&["commit-graph", "write", "--reachable"]);
    lose(&world, &middle);
    // The graph alone says yes.
    world.git_with(
        &[DOUBT],
        "2020-01-01T00:00:00Z",
        &["merge-base", "--is-ancestor", &world.tip, &last],
    );
    let answer = world.try_ask(&last, &last, &world.tip).unwrap();
    whole(&answer, "reader", "not known to be");
}

#[test]
fn a_tree_or_a_table_that_is_not_here_is_the_whole_push() {
    let world = World::new();
    world.write("src/a.rs", "changed\n");
    let head = world.commit();
    lose(&world, "HEAD^{tree}");
    let answer = world.ask(&head);
    whole(&answer, "destination", "diff-tree");
    assert_eq!(answer["base"], *world.tip);

    let world = World::new();
    lose(&world, &format!("HEAD:{TABLE}"));
    whole(&world.ask(&world.tip), "destination", "cat-file");
}

#[test]
fn a_malformed_question_is_refused() {
    let id = "1".repeat(40);
    let zero = "0".repeat(40);
    assert!(question(&id, &id, &id).is_ok());
    for bad in [zero.as_str(), "1111111", "HEAD", &"A".repeat(40), ""] {
        assert!(question(bad, &id, &id).is_err(), "{bad}");
        assert!(question(&id, bad, &id).is_err(), "{bad}");
        assert!(question(&id, &id, bad).is_err(), "{bad}");
    }
    let good = [
        "--candidate",
        &id,
        "--destination",
        &id,
        "--ref",
        "refs/heads/dev",
        "--reader-commit",
        &id,
        "--reader-cid",
        CID,
    ];
    assert!(parse(&good).is_ok());
    for bad in [
        "refs/tags/v1",
        "refs/heads/",
        "dev",
        "refs/heads/a b",
        "refs/heads/a\n",
    ] {
        let mut args = good;
        args[5] = bad;
        assert!(parse(&args).unwrap_err().contains("--ref"), "{bad:?}");
    }
    for missing in 0..5 {
        let mut args = good.to_vec();
        args.drain(missing * 2..missing * 2 + 2);
        assert!(parse(&args).unwrap_err().contains(good[missing * 2]));
    }
    assert!(parse(&good[..9]).unwrap_err().contains("needs a value"));
    let twice = [&good[..], &["--ref", "refs/heads/x"]].concat();
    assert!(parse(&twice).unwrap_err().contains("once"));
    let other = [&good[..], &["--carry", "x"]].concat();
    assert!(parse(&other).unwrap_err().contains("--carry"));
}

#[test]
fn a_git_that_cannot_answer_is_an_error_and_no_answer() {
    let world = World::new();
    let ask = question(&world.tip, &world.tip, &world.tip).unwrap();
    assert!(ask.clone().answer(&world.path("absent")).is_err());
    // Git stops at this file, so no repository above the temporary directory answers.
    let elsewhere = TempDir::new().unwrap();
    std::fs::write(elsewhere.path().join(".git"), "no repository\n").unwrap();
    assert!(ask.answer(elsewhere.path()).is_err());
    let cut = Output {
        status: ExitStatus::from_raw(9),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    assert!(Said::of("diff-tree", cut).is_err_and(|why| why.contains("cut")));
    assert!(entries(b"100644 blob 11\ta").is_err());
    assert!(entries(b"100644 blob\ta\0").is_err());
}

#[test]
fn the_first_step_is_told_and_every_list_is_filled() {
    let ask = |world: &World, head: &str| world.try_ask(&world.tip, head, head).unwrap();
    // Everything is wrong at once; each round takes away the step that was told.
    let world = World::with(&table(|t| t["version"] = json!(1)));
    let odd = world.dir.path().join(OsStr::from_bytes(b"src/\xff.rs"));
    std::fs::write(&odd, "x").unwrap();
    world.write(RUNNER, "changed\n");
    let answer = ask(&world, &world.commit());
    whole(&answer, "destination", "UTF-8");
    assert_eq!(answer["table"]["version"], 1);
    std::fs::remove_file(odd).unwrap();
    whole(&ask(&world, &world.commit()), "table", "version 2");

    let world = World::new();
    let mut wrong = vec![
        ("shared-judge", RUNNER),
        ("verifier", VERIFIER),
        ("grant", GRANT),
    ];
    for (_, path) in &wrong {
        world.write(path, "changed\n");
    }
    world.write(CROSSING, "changed\n");
    let mut head = world.commit();
    while !wrong.is_empty() {
        world.write(".husky/pre-push", "on disk only\n");
        let answer = ask(&world, &head);
        whole(&answer, wrong[0].0, wrong[0].1);
        for (step, path) in &wrong {
            assert_eq!(answer[step.trim_start_matches("shared-")], json!([path]));
        }
        assert_eq!(answer["substrate"], json!([CROSSING]));
        assert_eq!(answer["checkout"], json!([".husky/pre-push"]));
        assert_eq!(answer["reader"]["onDestination"], false);
        world.write(".husky/pre-push", "published\n");
        world.write(wrong.remove(0).1, "published\n");
        head = world.commit();
    }
    world.write(".husky/pre-push", "on disk only\n");
    whole(&ask(&world, &head), "checkout", ".husky/pre-push");
    world.write(".husky/pre-push", "published\n");
    whole(&ask(&world, &head), "reader", &head);
    unchanged(&world.ask(&head));
}

/// Every name below `dir` with its size and the time it was written.
fn listing(dir: &Path, into: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let found = path.symlink_metadata().unwrap();
        let written = found.modified().unwrap();
        into.insert(format!("{} {} {written:?}", path.display(), found.len()));
        if found.is_dir() {
            listing(&path, into);
        }
    }
}

#[test]
fn it_writes_nothing() {
    let world = World::new();
    world.write(RUNNER, "on disk only\n");
    let (mut before, mut after) = (BTreeSet::new(), BTreeSet::new());
    listing(world.dir.path(), &mut before);
    whole(&world.ask(&world.tip), "checkout", RUNNER);
    listing(world.dir.path(), &mut after);
    assert_eq!(before, after);
}

/// The classes that `fenceClass` in gate-fence-scope.mjs gave for these names with this table, no
/// import roots and nothing certified. A name it gives none, or puts with one gate, is in no list here.
#[test]
fn the_published_table_reads_as_it_does_in_the_javascript() {
    let table = Table::parse(&serde_json::from_str(PUBLISHED).unwrap()).unwrap();
    let given = "
        DEC .husky/pre-push.bash
        DEC .husky
        null .huskyrc
        DEC genesis/orchestrator/gate-runner.mjs
        GATE genesis/orchestrator/gate-runner.test.mjs
        null genesis/orchestrator/ci-fence-scope.md
        null genesis/orchestrator/sub/deep/x.md
        null genesis/orchestrator/.epr-meta/tool.mjs
        DEC genesis/orchestrator/.epr-metadata
        DEC genesis/orchestrator/gate-fence-scope.json
        DEC genesis/orchestrator/package.json
        GATE genesis/orchestrator/suite-reads.json
        GATE genesis/orchestrator/run-local-gate.sh
        DEC genesis/orchestrator/scripts/t2-receipt.sh
        null genesis/orchestrator-old/x.mjs
        DEC genesis/agentic/pool-policy.json
        GATE genesis/agentic/bin/pool-lib.sh
        null genesis/agentic/bin/cargo-pool
        DEC .claude/epr-meta/measures.yaml
        null .claude/epr-meta/policies.yaml
        DEC package.json
        null app/elohim-app/package.json
        DEC pnpm-lock.yaml
        DEC pnpm-workspace.yaml
        DEC .npmrc
        null justfile
        DEC elohim/eprfs/epr-cli/src/flow/gate_fence.rs
        DEC elohim/eprfs/epr-cli/src/flow/gate_fence/tests.rs
        null elohim/eprfs/epr-cli/src/flow/mod.rs
        SUB elohim/eprfs/epr-cli/src/peer.rs
        VERIFIER elohim/eprfs/epr-cli/src/peer/verdict_derivation.rs
        VERIFIER elohim/eprfs/epr-cli/src/peer/verdict_derivation/key.rs
        VERIFIER elohim/eprfs/epr-cli/src/peer/signed_build.rs
        null elohim/eprfs/epr-cli/src/peer/other.rs
        VERIFIER elohim/eprfs/epr-cli/src/artifact/gate_produce.rs
        VERIFIER elohim/epr-rea/src/participants.rs
        VERIFIER elohim/epr/src/signature.rs
        GRANT elohim/eprfs/epr-cli/src/flow/carry/admit.rs
        GRANT elohim/eprfs/epr-cli/src/flow/carry/grant/tests.rs
        null elohim/eprfs/epr-cli/src/flow/carry.rs
        SUB elohim/eprfs/eprfs-peer
        SUB elohim/eprfs/eprfs-peer/src/lib.rs
        null elohim/eprfs/eprfs-peerage/src/lib.rs
        GATE scripts/ci/publish_eprfs.py
        null genesis/docs/readme.md";
    for row in given.lines().filter(|row| !row.is_empty()) {
        let (javascript, path) = row.trim().split_once(' ').unwrap();
        let class = match javascript {
            "DEC" => Some(Class::Judge),
            "VERIFIER" => Some(Class::Verifier),
            "GRANT" => Some(Class::Grant),
            "SUB" => Some(Class::Substrate),
            _ => None,
        };
        assert_eq!(table.class(path.as_bytes()), class, "{path}");
    }
}
