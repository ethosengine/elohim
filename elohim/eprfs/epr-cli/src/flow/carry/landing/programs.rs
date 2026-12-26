//! The two programs a landing runs: the checks, which take their time with no lock held, and the ref
//! move, which runs while this device's flow log is locked and must be short.
//!
//! Both run from this device's own checkout. The checks program compares every other program of its
//! directory with the commit the landing builds on, and it cannot vouch for itself, so its own bytes
//! are compared here before it starts. That is done for the move as well.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::command::file_in;
use super::ChecksAnswer;
use crate::flow::carry::landing_grant::TRIAL_REFS;
use crate::process::build_command;

const PROGRAMS: &str = "genesis/orchestrator";
const CHECKS: &str = "landing-checks.mjs";
const MOVE: &str = "landing-move.mjs";
/// How long the move may take before it is told to stop.
const MOVE_LIMIT: Duration = Duration::from_secs(3);
/// How long the flow log is locked at most, counted from taking the lock, for a move that was told to
/// stop. Until it has ended it may still commit, and a stop recorded meanwhile would come too late
/// unseen. This stays below the 30 s a fold waits for the log.
const LOCKED_LIMIT: Duration = Duration::from_secs(23);
/// How long after taking the lock a move may still start: one told to stop is then heard for ten
/// seconds or more with the log locked.
pub(super) const START_LIMIT: Duration = Duration::from_secs(10);
/// How long the move is heard out after that. It ends a Git that hangs after 60 s, so by then it has
/// answered. Its Git lock file must not outlive it, so it is never killed outright.
const HEARD_OUT: Duration = Duration::from_secs(60);
pub(super) const LET_GO_EARLY: &str =
    "the flow log was let go before the move had ended, so a stop recorded \
    since then may have come too late";
/// The row of the checks about the forge.
const FORGE_TIP: &str = "forge-tip";
pub(super) const LEFT_BY_ANOTHER: &str =
    "the ref was at the candidate already, and another run of this landing has left its word here: whether \
    the flow log was still held when that one moved the ref is not known";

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
    /// Where the move found the ref, when it could read it.
    #[serde(default)]
    pub tip: Option<String>,
    /// The flow log was let go while the move still ran.
    #[serde(skip)]
    pub let_go_early: bool,
}

/// The path of `program` in the checkout at `root`, once its bytes are those `predecessor` holds.
fn own_program(root: &Path, predecessor: &str, program: &str) -> Result<String, String> {
    let relative = format!("{PROGRAMS}/{program}");
    let here = std::fs::read(root.join(&relative))
        .map_err(|error| format!("{relative} is not readable here: {error}"))?;
    if file_in(root, predecessor, &relative)? != here {
        return Err(format!(
            "{relative} here is not the one in {predecessor}; bring this checkout to that commit"
        ));
    }
    Ok(root.join(relative).display().to_string())
}

/// Whether a program of a landing may not see this variable of the caller's: a Git hook's, one that
/// changes how the gates are selected or answered, one that loads other code into node, or another `epr`.
fn withheld(name: &str) -> bool {
    name.starts_with("GIT_")
        || name.starts_with("GATE_")
        || matches!(name, "NODE_OPTIONS" | "NODE_PATH" | "EPR_BIN")
}

/// `node <args>` at `root` without what [`withheld`] names.
fn node(root: &Path, args: &[&str]) -> std::process::Command {
    let mut command = build_command("node", args, root, &[]);
    for (name, _) in std::env::vars_os() {
        if withheld(&name.to_string_lossy()) {
            command.env_remove(name);
        }
    }
    command.stdin(Stdio::null());
    command
}

/// Ask the checks about one landing on `git_ref`, and whether the forge is `away` when that is said.
pub(super) fn run_checks(
    root: &Path,
    git_ref: &str,
    away: bool,
    predecessor: &str,
    candidate: &str,
) -> Result<ChecksAnswer, String> {
    let program = own_program(root, predecessor, CHECKS)?;
    let at = root.display().to_string();
    checks_for(git_ref, away, |named| {
        let mut args = vec![program.as_str(), "--root", &at];
        args.extend(named.iter().flat_map(|name| ["--ref", name]));
        args.extend(away.then_some("--forge-away"));
        args.extend(["--gates", predecessor, candidate]);
        node(root, &args)
            .stderr(Stdio::inherit())
            .output()
            .map(|output| (output.status.code(), output.stdout))
            .map_err(|error| format!("node did not start: {error}"))
    })
}

/// The answer of the checks to `ask`, which is given the ref to name.
///
/// The program is the one the landing builds on, so it may be from before `--ref`. That one ends with its
/// usage and has judged nothing. It leaves out what only a branch needs, so for a branch there is then no
/// answer. A trial ref needs nothing more than it asks, so there it is asked again in its own words.
/// With the forge `away` each ref needs the row that says so, and an answer without it is none.
fn checks_for(
    git_ref: &str,
    away: bool,
    ask: impl Fn(Option<&str>) -> Result<(Option<i32>, Vec<u8>), String>,
) -> Result<ChecksAnswer, String> {
    let (code, stdout) = ask(Some(git_ref))?;
    if !takes_no_ref(code, &stdout) {
        let answer = read_checks(code, &stdout)?;
        let rows = answer.checks.iter().filter(|row| row.name == FORGE_TIP);
        let said = answer.forge_away.as_deref();
        if said != away.then_some(git_ref) || (away && answer.may_land && rows.count() != 1) {
            return Err(format!(
                "the {CHECKS} this landing builds on answers another question about the forge than was asked"
            ));
        }
        return Ok(answer);
    }
    if away || !git_ref.starts_with(TRIAL_REFS) {
        return Err(format!(
            "the {CHECKS} this landing builds on is from before --ref and leaves out what a landing on \
             {git_ref} needs; bring a newer one there by an ordinary push first"
        ));
    }
    let (code, stdout) = ask(None)?;
    read_checks(code, &stdout)
}

/// Whether the program ended with a usage that names no `--ref`.
fn takes_no_ref(code: Option<i32>, stdout: &[u8]) -> bool {
    code == Some(2)
        && serde_json::from_slice::<serde_json::Value>(stdout).is_ok_and(|said| {
            said["error"]
                .as_str()
                .is_some_and(|error| error.starts_with("usage: ") && !error.contains("--ref"))
        })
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

/// The program [`move_ref`] runs. It is asked for before the flow log is locked, since Git answers it.
pub(super) fn move_program(root: &Path, predecessor: &str) -> Result<String, String> {
    own_program(root, predecessor, MOVE)
}

/// The move [`move_ref`] makes.
pub(super) struct Move<'a> {
    pub program: &'a str,
    pub git_ref: &'a str,
    pub predecessor: &'a str,
    pub candidate: &'a str,
}

/// Move the ref from the predecessor to the candidate, with the flow log locked since `locked`. Once
/// `stopped` says so, a move that still runs is told to stop. `let_go` is called as soon as the move is over.
/// One that hangs keeps the log until [`LOCKED_LIMIT`] at most, and the answer says when the log was let go
/// before the end.
pub(super) fn move_ref(
    root: &Path,
    asked: &Move<'_>,
    locked: Instant,
    stopped: impl Fn() -> bool,
    let_go: impl FnOnce(),
) -> MoveAnswer {
    let child = node(
        root,
        &[
            asked.program,
            "--ref-only",
            "--ref",
            asked.git_ref,
            "--predecessor",
            asked.predecessor,
            "--candidate",
            asked.candidate,
        ],
    )
    .stdout(Stdio::piped())
    .stderr(Stdio::inherit())
    // A key typed at the terminal signals the whole group of this process. This process holds such a
    // signal until the move is over ([`super::hold`]) and tells the move itself, whose Git is not to get it.
    .process_group(0)
    .spawn();
    match child {
        Ok(child) => finish(child, &Limits::after(locked.elapsed()), stopped, let_go),
        Err(error) => MoveAnswer {
            outcome: RefMove::Refused,
            why: format!("node did not start: {error}"),
            tip: None,
            let_go_early: false,
        },
    }
}

/// How long each part of waiting for a move lasts.
struct Limits {
    /// Until it is told to stop, when nothing has stopped this process before.
    run: Duration,
    /// From then until the lock is let go.
    held: Duration,
    /// From then until it is no longer waited for.
    heard: Duration,
}

impl Limits {
    /// Those of a move that starts when the flow log has been locked for `locked`.
    fn after(locked: Duration) -> Self {
        Self {
            run: MOVE_LIMIT,
            held: LOCKED_LIMIT.saturating_sub(locked + MOVE_LIMIT),
            heard: HEARD_OUT,
        }
    }
}

/// Wait for the move, tell it to stop when it is out of time or this process is `stopped`, and read what it
/// says it did.
fn finish(
    mut child: Child,
    limits: &Limits,
    stopped: impl Fn() -> bool,
    let_go: impl FnOnce(),
) -> MoveAnswer {
    let mut ended = ended_within(&mut child, limits.run, stopped);
    if !ended {
        // A process id the kernel gave this child, which has not been waited for.
        if let Some(pid) = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        {
            // One that ended in the meantime is what is wanted, so a failure here says nothing.
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
        ended = ended_within(&mut child, limits.held, || false);
    }
    let_go();
    if ended {
        return answer_of(child);
    }
    let mut answer = if ended_within(&mut child, limits.heard, || false) {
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
        tip: None,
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

/// Whether `child` has ended within `limit`, and before `cut` says to wait no longer. A child that cannot
/// be asked has not.
fn ended_within(child: &mut Child, limit: Duration, cut: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    loop {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return true;
        }
        if started.elapsed() >= limit || cut() {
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

    /// What the program printed before it knew `--ref`, for the five words it is then given.
    const OLD_USAGE: &[u8] = br#"{"ok":false,"error":"usage: landing-checks.mjs [--root <repo>] [--gates] <predecessor commit> <candidate commit> (full ids)"}"#;

    /// A program from before `--ref` judges a trial ref as it always did, and a branch not at all.
    #[test]
    fn an_older_checks_program_is_no_answer_for_a_branch() {
        let asked = |git_ref: &str, old: bool| {
            let words = std::cell::RefCell::new(Vec::new());
            let answer = checks_for(git_ref, false, |named| {
                words.borrow_mut().push(named.map(str::to_string));
                Ok(if old && named.is_some() {
                    (Some(2), OLD_USAGE.to_vec())
                } else {
                    (Some(0), said(true, "pass"))
                })
            });
            (answer, words.into_inner())
        };
        for name in ["refs/heads/dev", "refs/trial/one"] {
            let (answer, words) = asked(name, false);
            assert!(answer.is_ok(), "{name}");
            assert_eq!(words, [Some(name.to_string())]);
        }
        let (answer, words) = asked("refs/heads/dev", true);
        assert!(answer.unwrap_err().contains("from before --ref"));
        assert_eq!(words, [Some("refs/heads/dev".to_string())]);
        let (answer, words) = asked("refs/trial/one", true);
        assert!(answer.is_ok());
        assert_eq!(words, [Some("refs/trial/one".to_string()), None]);
        // Any other failure is one, and is not asked about again.
        for (code, stdout) in [
            (Some(2), &br#"{"ok":false,"error":"no oracle"}"#[..]),
            (
                Some(2),
                br#"{"ok":false,"error":"usage: landing-checks.mjs [--ref <ref>] <p> <c>"}"#,
            ),
            (Some(1), OLD_USAGE),
            (None, OLD_USAGE),
        ] {
            let times = Cell::new(0);
            let answer = checks_for("refs/trial/one", false, |_| {
                times.set(times.get() + 1);
                Ok((code, stdout.to_vec()))
            });
            assert!(answer.is_err(), "{code:?}");
            assert_eq!(times.get(), 1, "{code:?}");
        }
    }

    #[test]
    fn with_the_forge_away_the_checks_say_so_once_and_of_this_ref() {
        const DEV: &str = "refs/heads/dev";
        const ONE: &str = "refs/trial/one";
        let answer = |names: &[&str], may_land: bool, of: Option<&str>| {
            let row = |name: &&str| json!({"name": name, "status": "pass"});
            let rows: Vec<_> = names.iter().map(row).collect();
            let mut said = json!({"answer": "landing-checks@1", "predecessor": "a", "candidate": "b",
                "mayLand": may_land, "why": [], "checks": rows, "gates": []});
            if let Some(of) = of {
                said["forgeAway"] = json!(of);
            }
            (
                Some(if may_land { 0 } else { 3 }),
                said.to_string().into_bytes(),
            )
        };
        for (git_ref, other) in [(DEV, ONE), (ONE, DEV)] {
            let asked = |away, names: &[&str], may_land, of| {
                checks_for(git_ref, away, |_| Ok(answer(names, may_land, of))).is_ok()
            };
            let of = Some(git_ref);
            assert!(asked(true, &["documents-only", "forge-tip"], true, of));
            assert!(!asked(true, &["documents-only"], true, of));
            assert!(!asked(true, &["forge-tip", "forge-tip"], true, of));
            assert!(!asked(true, &["forge-tip"], true, Some(other)));
            assert!(
                !asked(true, &["forge-tip"], true, None),
                "of the ordinary row"
            );
            assert!(asked(false, &["forge-tip"], true, None));
            assert!(!asked(false, &["forge-tip"], true, of));
            // Nothing more is asked of a change that may not land, and the reason is worth more.
            assert!(asked(true, &["documents-only"], false, of));
            // An older program is not asked again in words that leave the forge out.
            let times = Cell::new(0);
            let old = checks_for(git_ref, true, |_| {
                times.set(times.get() + 1);
                Ok((Some(2), OLD_USAGE.to_vec()))
            });
            assert!(old.is_err() && times.get() == 1);
        }
    }

    #[test]
    fn a_program_sees_nothing_that_changes_its_answer() {
        for name in [
            "GIT_DIR",
            "GATE_ORACLE",
            "GATE_RECIPE_SELECT",
            "NODE_OPTIONS",
            "NODE_PATH",
            "EPR_BIN",
        ] {
            assert!(withheld(name), "{name}");
        }
        for name in ["PATH", "HOME", "XDG_CONFIG_HOME", "NODE_EXTRA_CA_CERTS"] {
            assert!(!withheld(name), "{name}");
        }
    }

    /// The bound counts from taking the lock, whatever was judged before the move started.
    #[test]
    fn the_log_is_locked_no_longer_for_a_move_that_starts_late() {
        for locked in [Duration::ZERO, Duration::from_secs(4), START_LIMIT] {
            let limits = Limits::after(locked);
            assert_eq!(locked + limits.run + limits.held, LOCKED_LIMIT);
            assert!(limits.held >= Duration::from_secs(10));
        }
        assert_eq!(Limits::after(LOCKED_LIMIT).held, Duration::ZERO);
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
        let answer = finish(
            shell(&script),
            &limits,
            || false,
            || ended.set(Some(mark.exists())),
        );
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
