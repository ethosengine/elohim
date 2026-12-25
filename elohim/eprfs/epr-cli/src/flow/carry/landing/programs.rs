//! The two programs a landing runs: the checks, which take their time with no lock held, and the ref
//! move, which runs while this device's flow log is locked and must be short.
//!
//! Both run from this device's own checkout. The checks program compares every other program of its
//! directory with the commit the landing builds on, and it cannot vouch for itself, so its own bytes
//! are compared here before it starts. That is done for the move as well.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::ChecksAnswer;
use crate::process::build_command;

const PROGRAMS: &str = "genesis/orchestrator";
const CHECKS: &str = "landing-checks.mjs";
const MOVE: &str = "landing-move.mjs";
/// How long the move may take before it is told to stop.
const MOVE_LIMIT: Duration = Duration::from_secs(3);
/// How long the flow log stays locked for a move that was told to stop. Until it has ended it may still
/// commit, and a stop recorded meanwhile would come too late unseen. With [`MOVE_LIMIT`] this stays
/// below the 30 s a fold waits for the log.
const HELD_AFTER_STOP: Duration = Duration::from_secs(20);
/// How long the move is heard out after that. It ends a Git that hangs after 60 s, so by then it has
/// answered. Its Git lock file must not outlive it, so it is never killed outright.
const HEARD_OUT: Duration = Duration::from_secs(60);
const LET_GO_EARLY: &str = "the flow log was let go before the move had ended, so a stop recorded \
    since then may have come too late";

/// What became of the ref.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum RefMove {
    Moved,
    /// The ref was at the candidate already, moved by a run nobody recorded or by someone else.
    AlreadyThere,
    Refused,
    /// The move may or may not have happened. Whoever reads this looks at the ref.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct MoveAnswer {
    #[serde(rename = "state")]
    pub outcome: RefMove,
    #[serde(default, alias = "error")]
    pub why: String,
    /// The flow log was let go while the move still ran.
    #[serde(skip)]
    pub let_go_early: bool,
}

/// The path of `program` in the checkout at `root`, once its bytes are those `predecessor` holds.
fn own_program(root: &Path, predecessor: &str, program: &str) -> Result<String, String> {
    let relative = format!("{PROGRAMS}/{program}");
    let here = std::fs::read(root.join(&relative))
        .map_err(|error| format!("{relative} is not readable here: {error}"))?;
    let object = format!("{predecessor}:{relative}");
    let there = build_command("git", &["cat-file", "blob", &object], root, &[])
        .output()
        .map_err(|error| format!("git did not start: {error}"))?;
    if !there.status.success() {
        return Err(format!("{predecessor} holds no {relative}"));
    }
    if there.stdout != here {
        return Err(format!(
            "{relative} here is not the one in {predecessor}; bring this checkout to that commit"
        ));
    }
    Ok(root.join(relative).display().to_string())
}

/// `node <args>` at `root` with nothing of a Git hook's or of another `epr`'s environment.
fn node(root: &Path, args: &[&str]) -> std::process::Command {
    let mut command = build_command("node", args, root, &[]);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    command.env_remove("EPR_BIN").stdin(Stdio::null());
    command
}

/// Ask the checks about one landing.
pub(super) fn run_checks(
    root: &Path,
    predecessor: &str,
    candidate: &str,
) -> Result<ChecksAnswer, String> {
    let program = own_program(root, predecessor, CHECKS)?;
    let at = root.display().to_string();
    let output = node(
        root,
        &[&program, "--root", &at, "--gates", predecessor, candidate],
    )
    .stderr(Stdio::inherit())
    .output()
    .map_err(|error| format!("node did not start: {error}"))?;
    read_checks(output.status.code(), &output.stdout)
}

/// The answer in `stdout`, when the program ended as one that answered: 0 every check passes, 3 no.
fn read_checks(code: Option<i32>, stdout: &[u8]) -> Result<ChecksAnswer, String> {
    let passes = match code {
        Some(0) => true,
        Some(3) => false,
        Some(code) => {
            let cause = serde_json::from_slice::<serde_json::Value>(stdout)
                .ok()
                .and_then(|said| said["error"].as_str().map(|error| format!(": {error}")))
                .unwrap_or_default();
            return Err(format!(
                "the checks ended with {code}, which is no answer{cause}"
            ));
        }
        None => return Err("the checks were stopped by a signal".into()),
    };
    let answer: ChecksAnswer = serde_json::from_slice(stdout)
        .map_err(|error| format!("the checks printed no answer of the known shape: {error}"))?;
    if answer.every_check_passes() != passes {
        return Err("the checks' answer and their exit code disagree".into());
    }
    Ok(answer)
}

/// How long one small durable write takes where this repository keeps its refs. A move waits for the
/// same disk, and while others flood it one move has taken over half a minute.
pub(super) fn durable_write_time(root: &Path) -> std::io::Result<Duration> {
    let output = build_command("git", &["rev-parse", "--git-common-dir"], root, &[]).output()?;
    let common = String::from_utf8_lossy(&output.stdout);
    let common = common.trim_end();
    if !output.status.success() || common.is_empty() {
        return Err(std::io::Error::other("git names no directory of its own"));
    }
    durable_write_in(&root.join(common))
}

fn durable_write_in(dir: &Path) -> std::io::Result<Duration> {
    let path = dir.join(format!("landing-disk-probe.{}", std::process::id()));
    let started = Instant::now();
    let written = std::fs::File::create_new(&path).and_then(|mut file| {
        file.write_all(b"probe\n")?;
        file.sync_all()
    });
    let took = started.elapsed();
    if written.is_ok() {
        std::fs::remove_file(&path)?;
    }
    written.map(|()| took)
}

/// The program [`move_ref`] runs. It is asked for before the flow log is locked, since Git answers it.
pub(super) fn move_program(root: &Path, predecessor: &str) -> Result<String, String> {
    own_program(root, predecessor, MOVE)
}

/// Move `git_ref` from `predecessor` to `candidate`. `let_go` is called as soon as the move is over. One
/// that hangs keeps the flow log for [`MOVE_LIMIT`] and [`HELD_AFTER_STOP`] at most, and the answer says
/// when the log was let go before the end.
pub(super) fn move_ref(
    root: &Path,
    program: &str,
    git_ref: &str,
    predecessor: &str,
    candidate: &str,
    let_go: impl FnOnce(),
) -> MoveAnswer {
    let child = node(
        root,
        &[
            program,
            "--ref-only",
            "--ref",
            git_ref,
            "--predecessor",
            predecessor,
            "--candidate",
            candidate,
        ],
    )
    .stdout(Stdio::piped())
    .stderr(Stdio::inherit())
    .spawn();
    match child {
        Ok(child) => finish(child, &LIMITS, let_go),
        Err(error) => MoveAnswer {
            outcome: RefMove::Refused,
            why: format!("node did not start: {error}"),
            let_go_early: false,
        },
    }
}

/// How long each part of waiting for a move lasts.
struct Limits {
    /// Until it is told to stop.
    run: Duration,
    /// From then until the lock is let go.
    held: Duration,
    /// From then until it is no longer waited for.
    heard: Duration,
}

const LIMITS: Limits = Limits {
    run: MOVE_LIMIT,
    held: HELD_AFTER_STOP,
    heard: HEARD_OUT,
};

/// Wait for the move, tell it to stop when it is out of time, and read what it says it did.
fn finish(mut child: Child, limits: &Limits, let_go: impl FnOnce()) -> MoveAnswer {
    let mut ended = ended_within(&mut child, limits.run);
    if !ended {
        // A process id the kernel gave this child, which has not been waited for.
        if let Some(pid) = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        {
            // One that ended in the meantime is what is wanted, so a failure here says nothing.
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
        ended = ended_within(&mut child, limits.held);
    }
    let_go();
    if ended {
        return answer_of(child);
    }
    let mut answer = if ended_within(&mut child, limits.heard) {
        answer_of(child)
    } else {
        unknown("the move was told to stop and still runs".into())
    };
    if answer.outcome != RefMove::Refused {
        answer.let_go_early = true;
        answer.why = [answer.why.as_str(), LET_GO_EARLY]
            .into_iter()
            .filter(|why| !why.is_empty())
            .collect::<Vec<_>>()
            .join("; ");
    }
    answer
}

fn unknown(why: String) -> MoveAnswer {
    MoveAnswer {
        outcome: RefMove::Unknown,
        why,
        let_go_early: false,
    }
}

/// What a move that has ended said, when it ended as the program does that says so: 0 when the ref is at
/// the candidate, 3 when it refused. A refusal with another exit may have come after the commit.
fn answer_of(mut child: Child) -> MoveAnswer {
    let mut said = String::new();
    let read = child
        .stdout
        .take()
        .map(|mut stdout| stdout.read_to_string(&mut said));
    if !matches!(read, Some(Ok(_))) {
        return unknown("the move's answer could not be read".into());
    }
    let answer: MoveAnswer = match serde_json::from_str(&said) {
        Ok(answer) => answer,
        Err(error) => return unknown(format!("the move ended without an answer: {error}")),
    };
    let goes_with = match answer.outcome {
        RefMove::Moved | RefMove::AlreadyThere => 0,
        RefMove::Refused => 3,
        RefMove::Unknown => return answer,
    };
    match child.wait().map(|status| status.code()) {
        Ok(Some(code)) if code == goes_with => answer,
        ended => unknown(format!(
            "the move said {:?} and ended with {ended:?}: {}",
            answer.outcome, answer.why
        )),
    }
}

/// Whether `child` has ended within `limit`. A child that cannot be asked has not.
fn ended_within(child: &mut Child, limit: Duration) -> bool {
    let started = Instant::now();
    loop {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return true;
        }
        if started.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::process::Command;

    use serde_json::json;

    use super::*;

    fn said(may_land: bool, status: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "answer": "landing-checks@1",
            "predecessor": "p",
            "candidate": "c",
            "mayLand": may_land,
            "why": [],
            "checks": [{"name": "doc-cut", "status": status}],
            "gates": [],
        }))
        .unwrap()
    }

    #[test]
    fn the_disk_probe_leaves_nothing_behind_and_a_missing_directory_is_no_time() {
        let dir = tempfile::tempdir().unwrap();
        durable_write_in(dir.path()).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(durable_write_in(&dir.path().join("absent")).is_err());
    }

    #[test]
    fn an_answer_counts_only_with_the_exit_code_that_goes_with_it() {
        assert!(read_checks(Some(0), &said(true, "pass")).is_ok());
        assert!(read_checks(Some(3), &said(true, "refuse")).is_ok());
        assert!(read_checks(Some(3), &said(false, "refuse")).is_ok());
        for (code, answer) in [
            (Some(0), said(true, "refuse")),
            (Some(0), said(false, "pass")),
            (Some(3), said(true, "pass")),
            (Some(1), said(true, "pass")),
            (Some(2), said(true, "pass")),
            (None, said(true, "pass")),
            (Some(0), Vec::new()),
            (Some(0), b"{}".to_vec()),
        ] {
            assert!(read_checks(code, &answer).is_err(), "{code:?}");
        }
        let broke = read_checks(Some(2), br#"{"ok":false,"error":"no oracle"}"#);
        assert!(broke.unwrap_err().ends_with("no answer: no oracle"));
    }

    fn shell(script: &str) -> Child {
        Command::new("sh")
            .args(["-c", script])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    }

    const SHORT: Duration = Duration::from_millis(200);
    const LONG: Duration = Duration::from_secs(20);

    /// The answer, and whether the move had ended when the lock was given back.
    fn finished(script: &str, run: Duration, held: Duration) -> (MoveAnswer, bool) {
        let dir = tempfile::tempdir().unwrap();
        let mark = dir.path().join("ended");
        let script = format!("trap ': > {}' EXIT; {script}", mark.display());
        let ended = Cell::new(None);
        let limits = Limits {
            run,
            held,
            heard: LONG,
        };
        let answer = finish(shell(&script), &limits, || ended.set(Some(mark.exists())));
        (answer, ended.get().expect("the lock is given back"))
    }

    fn outcome(script: &str, run: Duration, held: Duration) -> RefMove {
        finished(script, run, held).0.outcome
    }

    #[test]
    fn a_move_is_believed_only_in_its_own_words() {
        let words = |word: &str| format!(r#"echo '{{"state":"{word}","moved":null,"why":""}}'"#);
        for (word, code, want) in [
            ("moved", 0, RefMove::Moved),
            ("already-there", 0, RefMove::AlreadyThere),
            ("refused", 3, RefMove::Refused),
            ("unknown", 4, RefMove::Unknown),
            ("landed", 0, RefMove::Unknown),
            ("moved", 3, RefMove::Unknown),
            ("already-there", 2, RefMove::Unknown),
            ("refused", 0, RefMove::Unknown),
        ] {
            let script = format!("{}; exit {code}", words(word));
            assert_eq!(outcome(&script, LONG, LONG), want, "{word} {code}");
        }
        let broke = r#"echo '{"state":"refused","moved":false,"error":"no such ref"}'; exit 2"#;
        let answer = finished(broke, LONG, LONG).0;
        assert_eq!(answer.outcome, RefMove::Unknown);
        assert!(answer.why.ends_with("no such ref"));
        assert_eq!(outcome("exit 0", LONG, LONG), RefMove::Unknown);
        assert_eq!(outcome("kill -9 $$", LONG, LONG), RefMove::Unknown);
    }

    /// Out of time is not "not moved": the program may have committed, so it is asked to stop and what
    /// it then says is what counts.
    #[test]
    fn a_move_out_of_time_is_told_to_stop_and_heard_out() {
        let tells =
            r#"trap 'echo "{\"state\":\"moved\"}"; exit 0' TERM; while :; do sleep 0.05; done"#;
        assert_eq!(outcome(tells, SHORT, LONG), RefMove::Moved);
        let silent = "trap 'exit 0' TERM; while :; do sleep 0.05; done";
        assert_eq!(outcome(silent, SHORT, LONG), RefMove::Unknown);
    }

    /// While it runs it may commit, so the lock is kept. Only one that takes too long loses it, and then
    /// the answer says what that means.
    #[test]
    fn the_lock_is_kept_until_the_move_has_ended_or_the_answer_says_otherwise() {
        let slow = r#"trap 'sleep 1; echo "{\"state\":\"moved\"}"; exit 0' TERM; while :; do sleep 0.05; done"#;
        let (answer, ended) = finished(slow, SHORT, LONG);
        assert!(ended);
        assert_eq!((answer.outcome, answer.why.as_str()), (RefMove::Moved, ""));
        assert!(!answer.let_go_early);
        let (answer, ended) = finished(slow, SHORT, SHORT);
        assert!(!ended);
        assert_eq!(
            (answer.outcome, answer.why.as_str()),
            (RefMove::Moved, LET_GO_EARLY)
        );
        assert!(answer.let_go_early);
    }
}
