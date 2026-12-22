//! Asks the exact bytes of another epr one question, privately.
//!
//! The bytes run from a private copy in an empty directory with an empty environment, so the
//! answer is what the bytes say and never what this device's state makes them say. The copy and
//! its directories are removed on every return.

use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::flow::memory::recall::{bounded_command, ProcessOutcome};

/// How long a probed epr may take to answer.
pub(crate) const DEADLINE: Duration = Duration::from_secs(30);

/// Run one probe command under the shared output and time bounds.
pub(crate) fn bounded(
    command: std::process::Command,
    output_limit: usize,
    seconds: f64,
) -> std::io::Result<ProcessOutcome> {
    bounded_command(command, output_limit, seconds, None)
}

/// Ask `bytes` the command line `question` and return its trimmed standard output.
///
/// # Errors
///
/// A printable reason when the copy cannot be made or run, exceeds [`DEADLINE`], exits non-zero
/// or answers with something other than UTF-8.
pub(crate) fn answer(bytes: &[u8], question: &[&str]) -> Result<String, String> {
    answer_using(bytes, question, DEADLINE, bounded)
}

/// [`answer`] with its deadline and its runner supplied.
pub(crate) fn answer_using(
    bytes: &[u8],
    question: &[&str],
    deadline: Duration,
    mut run: impl FnMut(std::process::Command, usize, f64) -> std::io::Result<ProcessOutcome>,
) -> Result<String, String> {
    let asked = question
        .iter()
        .copied()
        .filter(|word| !word.starts_with('-'))
        .collect::<Vec<_>>()
        .join(" ");

    const OUTPUT_LIMIT: usize = 64 * 1024;
    let private = tempfile::Builder::new()
        .prefix("epr-probe-")
        .tempdir()
        .map_err(|error| format!("cannot create private epr probe: {error}"))?;
    std::fs::set_permissions(private.path(), std::fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("cannot protect private epr probe: {error}"))?;
    let make_dir = |name: &str| -> Result<PathBuf, String> {
        let path = private.path().join(name);
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
            .create(&path)
            .map_err(|error| format!("cannot create empty probe {name}: {error}"))?;
        Ok(path)
    };
    let environment = make_dir("environment")?;
    let cwd = make_dir("cwd")?;
    let binary = private.path().join("epr");
    write_probe_executable(&binary, bytes)
        .map_err(|error| format!("cannot create private epr probe: {error}"))?;

    const BACKOFFS: [Duration; 4] = [
        Duration::from_millis(10),
        Duration::from_millis(20),
        Duration::from_millis(40),
        Duration::from_millis(80),
    ];
    let started = std::time::Instant::now();
    let mut attempt = 0;
    let output = loop {
        let remaining = deadline.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err(format!(
                "cannot run private epr probe: executable remained busy for {attempt} attempts"
            ));
        }
        let mut command = std::process::Command::new(&binary);
        command
            .args(question)
            .current_dir(&cwd)
            .env_clear()
            .env("HOME", &environment)
            .env("XDG_CONFIG_HOME", &environment)
            .env("XDG_CACHE_HOME", &environment)
            .env("XDG_DATA_HOME", &environment);
        attempt += 1;
        match run(command, OUTPUT_LIMIT, remaining.as_secs_f64()) {
            Ok(output) => break output,
            Err(error)
                if error.raw_os_error() == Some(libc::ETXTBSY) && attempt <= BACKOFFS.len() =>
            {
                std::thread::sleep(BACKOFFS[attempt - 1].min(remaining));
            }
            Err(error) => {
                return Err(format!(
                    "cannot run private epr probe after {attempt} attempt(s): {error}"
                ))
            }
        }
    };
    if let Some(error) = output.error {
        return Err(format!(
            "private epr probe did not answer {asked} within {}s: {error}",
            deadline.as_secs_f64()
        ));
    }
    if output.status != Some(0) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = stderr
            .lines()
            .find(|line| !line.trim().is_empty())
            .or_else(|| stdout.lines().find(|line| !line.trim().is_empty()))
            .unwrap_or("no diagnostic")
            .trim();
        return Err(format!(
            "private epr probe exited {}: {detail}",
            output
                .status
                .map_or_else(|| "by signal".into(), |code| code.to_string())
        ));
    }
    let answer = std::str::from_utf8(&output.stdout)
        .map_err(|error| format!("{asked} answer is not UTF-8: {error}"))?;
    Ok(answer.trim().to_owned())
}

/// Create the executable in a short-lived writer process, not in this multithreaded parent.
/// A sibling fork of the parent therefore cannot inherit a writable descriptor for the inode
/// that will be executed. The writer exits, and `waitpid` observes that exit, before the probe.
fn write_probe_executable(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "private probe path contains NUL",
        )
    })?;
    // SAFETY: the child performs only async-signal-safe syscalls before `_exit`; it does not
    // allocate, unwind, or touch Rust synchronization inherited from the multithreaded parent.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(std::io::Error::last_os_error());
    }
    if pid == 0 {
        // SAFETY: `path` is a live NUL-terminated string, and every operation before `_exit` is
        // an async-signal-safe syscall over child-owned descriptors and the inherited byte slice.
        unsafe {
            let fd = libc::open(
                path.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC,
                0o700,
            );
            if fd < 0 || libc::fchmod(fd, 0o700) != 0 {
                libc::_exit(120);
            }
            let mut written = 0;
            while written < bytes.len() {
                let count =
                    libc::write(fd, bytes[written..].as_ptr().cast(), bytes.len() - written);
                if count <= 0 {
                    libc::_exit(121);
                }
                written += count as usize;
            }
            if libc::fsync(fd) != 0 || libc::close(fd) != 0 {
                libc::_exit(122);
            }
            libc::_exit(0);
        }
    }

    let mut status = 0;
    loop {
        // SAFETY: `pid` is the one child created above and `status` is writable for this call.
        let waited = unsafe { libc::waitpid(pid, &mut status, 0) };
        if waited == pid {
            break;
        }
        if waited < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
    if libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0 {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "private probe writer failed with wait status {status}"
        )))
    }
}
