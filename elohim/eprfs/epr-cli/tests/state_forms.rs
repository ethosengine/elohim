//! `epr state`: what a release answers from an empty environment, and how two releases compare.
#![cfg(feature = "peer")]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const EPR: &str = env!("CARGO_BIN_EXE_epr");

/// Run this epr with no environment, no home and no repository.
fn epr(args: &[&str]) -> Output {
    let empty = tempfile::tempdir().unwrap();
    let output = Command::new(EPR)
        .args(args)
        .env_clear()
        .current_dir(empty.path())
        .output()
        .unwrap();
    assert_eq!(
        std::fs::read_dir(empty.path()).unwrap().count(),
        0,
        "`epr state` wrote a file"
    );
    output
}

/// A stand-in epr that answers only `state forms --json`.
fn release(dir: &Path, name: &str, answer: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(
        &path,
        format!("#!/bin/sh\n[ \"$*\" = 'state forms --json' ] || exit 2\necho '{answer}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    path
}

fn compare(candidate: &Path, installed: &Path) -> Output {
    epr(&[
        "state",
        "compare",
        "--candidate",
        candidate.to_str().unwrap(),
        "--installed",
        installed.to_str().unwrap(),
        "--json",
    ])
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn forms_answers_from_an_empty_environment() {
    let output = epr(&["state", "forms", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for list in ["reads", "writes"] {
        let names = answer[list].as_array().unwrap();
        for store in [
            "flow-log/",
            "head-table/",
            "serve-statement/",
            "served-stores/",
            "payload-store/",
        ] {
            assert!(
                names
                    .iter()
                    .any(|name| name.as_str().unwrap().starts_with(store)),
                "{store} is missing from {list}: {answer}"
            );
        }
    }
    assert_eq!(stdout(&output), stdout(&epr(&["state", "forms", "--json"])));
}

#[test]
fn a_release_is_compatible_with_itself() {
    let output = compare(Path::new(EPR), Path::new(EPR));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        stdout(&output).trim(),
        r#"{"compatible":true,"unreadable":[]}"#
    );
}

#[test]
fn the_roles_decide_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let old = release(dir.path(), "old", r#"{"reads":["a/v1"],"writes":["a/v1"]}"#);
    let new = release(
        dir.path(),
        "new",
        r#"{"reads":["a/v1","a/v2"],"writes":["a/v2"]}"#,
    );
    let upgrade = compare(&new, &old);
    assert_eq!(upgrade.status.code(), Some(1), "{upgrade:?}");
    assert_eq!(
        stdout(&upgrade).trim(),
        r#"{"compatible":false,"unreadable":["a/v2"]}"#
    );
    assert_eq!(compare(&old, &new).status.code(), Some(0));
}

#[test]
fn a_release_that_does_not_answer_is_named_with_its_role() {
    let dir = tempfile::tempdir().unwrap();
    let good = release(
        dir.path(),
        "good",
        r#"{"reads":["a/v1"],"writes":["a/v1"]}"#,
    );
    let empty = release(dir.path(), "empty", r#"{"reads":[],"writes":[]}"#);
    let absent = dir.path().join("absent");
    for (candidate, installed, role) in [
        (&good, &empty, "installed"),
        (&empty, &good, "candidate"),
        (&good, &absent, "installed"),
    ] {
        let output = compare(candidate, installed);
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        let told = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(told.contains(&format!("the {role} epr")), "{told}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn wrong_arguments_exit_with_usage() {
    for args in [
        &["state"][..],
        &["state", "forms"],
        &["state", "compare", "old", "new"],
        &["state", "compare", "--candidate", "a"],
        &["state", "compare", "--candidate", "--installed", "a"],
        &["state", "compare", "--candidate", "a", "--candidate", "b"],
    ] {
        let output = epr(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
    }
    let help = epr(&["state", "--help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(stdout(&help).contains("--candidate"));
}
