//! Help is a QUESTION, not an error.
//!
//! An agent discovering this CLI walks down four layers — `epr`, `epr flow`, `epr flow memory`,
//! `epr flow memory recall` — and before 2026-09-11 three of them answered "what do you offer" with
//! usage on STDERR and a non-zero exit. A refusal per layer is not a discovery surface: a caller
//! that treats a non-zero exit as failure (a script, a hook, an agent with a bounded retry budget)
//! learns that asking was a mistake. Each layer is asserted separately because each one is a
//! different dispatcher, and a shared helper would prove only that the helper works.

use std::process::Command;

fn answer(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(args)
        // The caller's session is not the subject: with this set, epr opens one first and may warn.
        .env_remove("EPR_SESSION_LAZY")
        .output()
        .expect("epr runs");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!(
        out.status.code(),
        Some(0),
        "`epr {}` exited non-zero\nstdout: {stdout}\nstderr: {stderr}",
        args.join(" ")
    );
    assert!(
        stderr.is_empty(),
        "`epr {}` answered on stderr: {stderr}",
        args.join(" ")
    );
    assert!(
        stdout.contains("usage:"),
        "`epr {}` printed no usage: {stdout}",
        args.join(" ")
    );
    stdout
}

#[test]
fn the_root_command_answers_help_on_stdout() {
    let out = answer(&["--help"]);
    assert!(out.contains("flow"), "{out}");
    assert_eq!(answer(&["-h"]), out);
}

/// The full usage writes `flow ...` and names no verb below it, so a caller who must stop a landing
/// or update a device cannot find the verb there. The task list names it, above the usage. Every
/// entry is compared whole, so none can be lost or misspelt unseen.
#[test]
fn the_root_help_names_a_verb_for_each_task() {
    let out = answer(&["--help"]);
    let listed: Vec<&str> = out
        .lines()
        .skip_while(|line| !line.starts_with("by task"))
        .skip(1)
        .take_while(|line| !line.is_empty())
        .collect();
    let expected = [
        (
            "find your place",
            "epr session id | epr device status | epr flow context <path>",
        ),
        (
            "see who else works",
            "epr flow presence | epr flow stations --sprint",
        ),
        (
            "take and finish work",
            "epr flow claim ... | epr flow fulfill ... | epr flow note ...",
        ),
        (
            "may a landing go ahead",
            "epr flow landing mode | epr flow halts | epr flow landing admit ...",
        ),
        ("stop peer landings", "epr flow halt --why <line>"),
        (
            "lift a stop (steward)",
            "epr flow unhalt <halt-cid> --why <line>",
        ),
        (
            "update this device",
            "epr device arrive | epr device updates status | epr bin follow --tool epr",
        ),
        (
            "check the peer daemon",
            "epr peer status | epr device supervise --status",
        ),
        ("what the steward said", "epr covenant show"),
        ("check before a push", "epr check | epr ready | epr doctor"),
    ];
    assert_eq!(listed.len(), expected.len(), "{out}");
    for (line, (task, verbs)) in listed.iter().zip(expected) {
        assert_eq!(
            line.trim_start().strip_prefix(task).map(str::trim),
            Some(verbs),
            "{task}"
        );
    }
}

/// A build without the peer lacks some of the verbs the tasks name, and its help says which.
#[test]
fn the_root_help_says_when_the_peer_verbs_are_missing() {
    let missing = cfg!(not(feature = "peer"));
    let said = answer(&["--help"]).contains("built without the peer");
    assert_eq!(said, missing);
}

/// The verbs that decide or stop a landing answer for themselves. They come with `peer`.
#[cfg(feature = "peer")]
#[test]
fn the_landing_verbs_of_the_root_help_answer_help_on_stdout() {
    for verb in ["halt", "halts", "landing"] {
        answer(&["flow", verb, "--help"]);
    }
}

/// The root help writes `epr flow claim ...`, which sends the reader here for the rest. Each option
/// the verb takes is named.
#[test]
fn the_verbs_that_take_and_finish_work_answer_help_on_stdout() {
    let options = [
        ("claim", &["--on", "--brief", "--serves", "--supersede"][..]),
        (
            "fulfill",
            &[
                "--on",
                "--report",
                "--status",
                "--commit",
                "--defer-planning-tick",
                "--dry-run",
                "--surface-prefix",
            ][..],
        ),
    ];
    for (verb, own) in options {
        let out = answer(&["flow", verb, "--help"]);
        for option in own.iter().chain(&["--session", "--as", "--json", "--root"]) {
            assert!(out.contains(option), "{verb} does not name {option}: {out}");
        }
        assert_eq!(answer(&["flow", verb, "-h"]), out);
    }
}

/// `check` once took `--help` for a path: it exited 0 and said nothing about its use.
#[test]
fn the_verbs_that_check_before_a_push_answer_help_on_stdout() {
    for (verb, option) in [
        ("check", "[PATH...]"),
        ("ready", "--target"),
        ("doctor", "--exercise"),
    ] {
        let out = answer(&[verb, "--help"]);
        assert!(out.contains(option), "{verb} does not name {option}: {out}");
        assert_eq!(answer(&[verb, "-h"]), out);
    }
}

#[test]
fn the_verbs_about_this_device_and_its_covenant_answer_help_on_stdout() {
    for (args, option) in [
        (["device", "status"], "--would"),
        (["device", "arrive"], "--strict"),
        (["device", "updates"], "epr device updates"),
        (["covenant", "show"], "--session"),
    ] {
        let out = answer(&[args[0], args[1], "--help"]);
        assert!(
            out.contains(option),
            "{args:?} does not name {option}: {out}"
        );
        assert_eq!(answer(&[args[0], args[1], "-h"]), out);
    }
    assert!(answer(&["covenant", "--help"]).contains("covenant"));
}

#[test]
fn the_flow_family_answers_help_on_stdout() {
    let out = answer(&["flow", "--help"]);
    assert!(out.contains("memory"), "{out}");
}

#[test]
fn the_memory_shell_answers_help_and_names_its_operations() {
    let out = answer(&["flow", "memory", "--help"]);
    assert!(out.contains("recall"), "{out}");
    // A caller who named NO operation asked the same question and gets the same answer.
    let bare = answer(&["flow", "memory"]);
    assert!(bare.contains("collective"), "{bare}");
    assert!(bare.contains("recall"), "{bare}");
}

#[test]
fn the_recall_executor_answers_help_on_stdout() {
    let out = answer(&["flow", "memory", "recall", "--help"]);
    assert!(out.contains("--session"), "{out}");
    assert!(out.contains("open"), "{out}");
}

#[test]
fn the_semantic_index_answers_help_on_stdout() {
    let out = answer(&["flow", "memory", "index", "--help"]);
    assert!(out.contains("fold"), "{out}");
    assert!(out.contains("status"), "{out}");
    assert!(answer(&["flow", "memory", "--help"]).contains("index"));
}
