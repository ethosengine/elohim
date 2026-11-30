//! Wait out ETXTBSY on a file a test has just written and is about to run (backlog row 156).
//!
//! The integration-test twin of `fork_test::settle_exec` in the library's unit tests (that one is
//! proved against a child parked before exec; this crate cannot reach it).

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long [`settle_exec`] waits out ETXTBSY before it calls the file stuck.
const BUDGET: Duration = Duration::from_millis(500);

/// A test that writes a script and then runs it, or hands its path to the code under test, can
/// meet "Text file busy": a sibling test thread that forked while the file's write descriptor
/// was open holds an inherited copy until its own child execs, and every exec of that inode
/// meanwhile fails. Renaming the file into place does not help, since the inode is the same.
/// Call this after the file is written and closed. It execs `path` with `probe` (arguments that
/// make it exit at once with no effect the test observes), retrying only on ETXTBSY with a short
/// backoff, and panics naming ETXTBSY past [`BUDGET`]. Once one exec succeeds no write
/// descriptor is open anywhere: the test closed its own and no later fork can inherit one.
pub fn settle_exec(path: &Path, probe: &[&str]) {
    let started = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        let run = Command::new(path)
            .args(probe)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match run {
            Ok(_) => return,
            Err(error) if error.raw_os_error() == Some(libc::ETXTBSY) => {
                assert!(
                    started.elapsed() < BUDGET,
                    "{} stayed ETXTBSY (Text file busy) for {BUDGET:?}",
                    path.display()
                );
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(50));
            }
            Err(error) => panic!("{}: probe exec failed: {error}", path.display()),
        }
    }
}
