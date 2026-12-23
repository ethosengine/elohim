//! Learning of a death without consuming it, then consuming it with its accounting.
//!
//! The supervision loop must know a child died *before* it decides anything, and it must
//! still be able to read the kernel's accounting when it acts. Those two needs conflict for
//! anyone who reaps with a plain `wait`: the first successful wait destroys the zombie and
//! every fact attached to it. So the order here is fixed (spec §12 item 19):
//!
//! 1. [`wait_nowait`] — `waitid(P_PID, WEXITED|WNOWAIT|WNOHANG)` learns of the death and
//!    deliberately leaves the zombie in place;
//! 2. [`proc_status_sample`] — best-effort `/proc` read while that zombie still exists;
//! 3. [`reap_with_rusage`] — `wait4` consumes it and returns `rusage`, which is where peak
//!    RSS and CPU time come from, because a zombie's `/proc/<pid>/status` has neither.
//!
//! `std::process::Child::wait` is never used for a supervised child: it would consume the
//! exit status the witness is made of.

use std::fs;

use ark_core::{exit::ExitClass, sample::ProcessSample};
use nix::sys::signal::{sigaction, SaFlags, SigAction, SigHandler, SigSet, Signal};

/// What a non-consuming wait observed.
#[derive(Clone, Debug, PartialEq)]
pub enum WaitEvent {
    /// The child has not terminated.
    StillRunning,
    /// The child has terminated and has NOT been reaped.
    Exited {
        /// The kernel's termination cause.
        class: ExitClass,
        /// Whatever `/proc` still holds for the zombie; often mostly empty.
        sample: ProcessSample,
    },
}

/// A failure while learning of, or consuming, a child's death.
#[derive(thiserror::Error, Debug)]
pub enum ReapError {
    /// The pid is not a child of this process (or has already been reaped).
    #[error("no such child: {pid}")]
    NoSuchChild {
        /// The pid that was waited on.
        pid: u32,
    },
    /// `waitid` failed for a reason other than the child not existing.
    #[error("waitid({pid}): {message}")]
    Wait {
        /// The pid that was waited on.
        pid: u32,
        /// The operating-system error.
        message: String,
    },
    /// `wait4` failed for a reason other than the child not existing.
    #[error("wait4({pid}): {message}")]
    Reap {
        /// The pid that was reaped.
        pid: u32,
        /// The operating-system error.
        message: String,
    },
    /// The process could not become a subreaper.
    #[error("prctl(PR_SET_CHILD_SUBREAPER): {message}")]
    Subreaper {
        /// The operating-system error.
        message: String,
    },
}

/// What a bounded wait for a child's exit found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitWait {
    /// It has exited and is unreaped, so its pid is still its own.
    Unreaped,
    /// No child of this process has that pid. It was reaped elsewhere, and the pid may already be
    /// another process's: it is neither signalled nor waited on again.
    NotOurs,
    /// It had not exited when the bound ran out.
    NotYet,
}

/// Waits for `pid` to exit, for at most `patience`. Nothing is reaped.
pub fn exits_within(pid: u32, patience: std::time::Duration) -> ExitWait {
    let begun = std::time::Instant::now();
    loop {
        match wait_nowait(pid) {
            Ok(WaitEvent::Exited { .. }) => return ExitWait::Unreaped,
            Err(ReapError::NoSuchChild { .. }) => return ExitWait::NotOurs,
            _ if begun.elapsed() < patience => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => return ExitWait::NotYet,
        }
    }
}

/// Learns whether a child has died, without consuming its exit status.
///
/// `WNOWAIT` is the whole point: the caller may observe the same death repeatedly until it
/// is ready to reap, so a witness can be written before the status is destroyed.
///
/// It asks the kernel itself: nix's `waitid` answers `EINVAL` for a death by a real-time signal,
/// which its `Signal` cannot name.
pub fn wait_nowait(pid: u32) -> Result<WaitEvent, ReapError> {
    let info = loop {
        // SAFETY: `siginfo_t` is plain old data with no invalid bit patterns. Zeroed, its pid
        // stays 0 when `WNOHANG` finds nothing.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a live, correctly typed local, and `waitid` writes only through it.
        let answered = unsafe {
            libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOWAIT | libc::WNOHANG,
            )
        };
        if answered == 0 {
            break info;
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINTR) => {}
            Some(libc::ECHILD) => return Err(ReapError::NoSuchChild { pid }),
            _ => {
                return Err(ReapError::Wait {
                    pid,
                    message: error.to_string(),
                })
            }
        }
    };
    // SAFETY: a successful `waitid` leaves either the zeroed value or a filled SIGCHLD one, and
    // both hold these two integers.
    let (seen, status) = unsafe { (info.si_pid(), info.si_status()) };
    if seen == 0 {
        return Ok(WaitEvent::StillRunning);
    }
    let class = match info.si_code {
        libc::CLD_EXITED => ExitClass::Exited { code: status },
        libc::CLD_KILLED | libc::CLD_DUMPED => ExitClass::Signaled {
            signal: status,
            core_dumped: info.si_code == libc::CLD_DUMPED,
        },
        // Not a death: a child that is traced reports its stops here, asked for or not.
        _ => return Ok(WaitEvent::StillRunning),
    };
    Ok(exited(pid, class))
}

fn exited(pid: u32, class: ExitClass) -> WaitEvent {
    WaitEvent::Exited {
        class,
        sample: proc_status_sample(pid).unwrap_or_default(),
    }
}

/// Reads what `/proc` currently holds for a process, best effort.
///
/// Every field is optional because every one of them can be denied or absent: a zombie keeps
/// its `status` file but loses its memory counters, and `io` is unreadable for a process
/// this one does not own. Returns `None` only when the process itself is gone.
pub fn proc_status_sample(pid: u32) -> Option<ProcessSample> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let mut sample = ProcessSample::default();

    for line in status.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key {
            "VmHWM" => sample.max_rss_bytes = kib_value(value),
            "VmRSS" => sample.rss_bytes = kib_value(value),
            "Threads" => sample.threads = value.parse().ok(),
            _ => {}
        }
    }

    sample.fds = fs::read_dir(format!("/proc/{pid}/fd"))
        .ok()
        .map(|entries| entries.filter(Result::is_ok).count() as u32);
    sample.oom_score_adj = fs::read_to_string(format!("/proc/{pid}/oom_score_adj"))
        .ok()
        .and_then(|value| value.trim().parse().ok());

    if let Ok(io) = fs::read_to_string(format!("/proc/{pid}/io")) {
        for line in io.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim().parse().ok();
            match key {
                "read_bytes" => sample.io_read_bytes = value,
                "write_bytes" => sample.io_write_bytes = value,
                _ => {}
            }
        }
    }

    Some(sample)
}

/// Consumes a dead child and returns its termination cause with the kernel's accounting.
///
/// The returned sample carries only what `rusage` knows — peak RSS and CPU time — and
/// deliberately does not re-read `/proc`: the pid is free for reuse the instant `wait4`
/// returns, so a read after the reap could describe a different process entirely.
pub fn reap_with_rusage(pid: u32) -> Result<(ExitClass, ProcessSample), ReapError> {
    let mut status: libc::c_int = 0;
    // SAFETY: `rusage` is plain old data with no invalid bit patterns, and zeroing is how a
    // libc caller initializes the out-parameter `wait4` fills.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `status` and `usage` are live, correctly typed locals owned by this frame, and
        // `wait4` writes only through those two pointers.
        let reaped = unsafe { libc::wait4(pid as libc::pid_t, &mut status, 0, &mut usage) };
        if reaped >= 0 {
            break;
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINTR) => {}
            Some(libc::ECHILD) => return Err(ReapError::NoSuchChild { pid }),
            _ => {
                return Err(ReapError::Reap {
                    pid,
                    message: error.to_string(),
                })
            }
        }
    }

    let sample = ProcessSample {
        max_rss_bytes: Some(usage.ru_maxrss.max(0) as u64 * 1024),
        user_us: Some(timeval_us(usage.ru_utime)),
        system_us: Some(timeval_us(usage.ru_stime)),
        ..ProcessSample::default()
    };

    Ok((ExitClass::from_raw_wait_status(status), sample))
}

/// Declares this process the reaper of its orphaned descendants.
///
/// A conductor that forks and dies leaves grandchildren whose parent becomes pid 1 unless
/// the envelope claims them — and a death nobody is the parent of is a death nobody can
/// witness. `PR_SET_PDEATHSIG` is deliberately never set on a child: the envelope decides
/// when a conductor dies, not the kernel.
pub fn become_subreaper() -> Result<(), ReapError> {
    let on: libc::c_ulong = 1;
    let unused: libc::c_ulong = 0;
    // SAFETY: `PR_SET_CHILD_SUBREAPER` takes its arguments by value and writes through no
    // pointer; the call only sets a flag on the calling process.
    let result = unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, on, unused, unused, unused) };

    if result != 0 {
        return Err(ReapError::Subreaper {
            message: std::io::Error::last_os_error().to_string(),
        });
    }
    Ok(())
}

/// Sets SIGCHLD to its default disposition for this whole process, and never restores it.
///
/// Everything in this module needs a dead child to stay a zombie until it is reaped. An
/// ignored SIGCHLD (`SIG_IGN`, or `SA_NOCLDWAIT`) survives `exec`, and under it the kernel
/// reaps every child the moment it dies: [`wait_nowait`] and [`reap_with_rusage`] then answer
/// `ECHILD`, so the witness, the exit class and the rusage are lost, and a signal sent after
/// a poll that saw the child alive can reach a process that has since taken its pid. With
/// SIGCHLD at its default the zombie holds the pid until this process reaps it.
///
/// For a binary's `main`, called before anything is spawned: a fresh process image has no
/// child that relies on the disposition it inherited, so there is nothing to restore. Never
/// call it from a library running inside a host, whose own children may rely on what it set.
pub fn default_sigchld() -> std::io::Result<()> {
    let action = SigAction::new(SigHandler::SigDfl, SaFlags::empty(), SigSet::empty());
    // SAFETY: installing `SIG_DFL` runs no handler code, so no signal-safety rule applies; and
    // with no flags `SA_NOCLDWAIT` is cleared with it.
    unsafe { sigaction(Signal::SIGCHLD, &action) }
        .map(drop)
        .map_err(std::io::Error::from)
}

/// Parses a `/proc` `"1234 kB"` field into bytes.
fn kib_value(value: &str) -> Option<u64> {
    value
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()
        .map(|kib| kib * 1024)
}

fn timeval_us(time: libc::timeval) -> u64 {
    time.tv_sec.max(0) as u64 * 1_000_000 + time.tv_usec.max(0) as u64
}

#[cfg(test)]
mod bounded_reap_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Starting a program as a traced child stops it, and the parent's wait reports that stop
    /// although only deaths were asked for.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_traced_childs_stop_is_not_its_death() {
        use std::os::unix::process::CommandExt as _;
        let mut command = std::process::Command::new("/bin/sleep");
        command.arg("300");
        // SAFETY: the hook makes one async-signal-safe system call, whose other arguments
        // PTRACE_TRACEME ignores, and allocates nothing.
        unsafe {
            command.pre_exec(|| {
                let unused = std::ptr::null_mut::<libc::c_void>();
                if libc::ptrace(libc::PTRACE_TRACEME, 0 as libc::pid_t, unused, unused) == 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            });
        }
        let pid = command.spawn().unwrap().id();
        let begun = Instant::now();
        let stopped = loop {
            // Unreadable reads as not stopped, so that the child is always ended below.
            let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            if stat.rsplit(") ").next().is_some_and(|s| s.starts_with('t')) {
                break true;
            }
            if begun.elapsed() > Duration::from_secs(10) {
                break false;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let seen = wait_nowait(pid);
        // SAFETY: plain integers; this test's own child. Never leave it running.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        let died = exits_within(pid, Duration::from_secs(10));
        let class = reap_with_rusage(pid).map(|(class, _)| class);
        assert!(stopped, "the child never stopped for its tracer");
        assert_eq!(seen.unwrap(), WaitEvent::StillRunning);
        assert_eq!(died, ExitWait::Unreaped, "its real death is still seen");
        assert_eq!(
            class.unwrap(),
            ExitClass::Signaled {
                signal: 9,
                core_dumped: false
            }
        );
    }

    #[test]
    fn a_child_that_does_not_die_is_not_waited_on_past_the_bound() {
        let pid = std::process::Command::new("/bin/sh")
            .args(["-c", "exec sleep 30"])
            .spawn()
            .unwrap()
            .id();
        let begun = Instant::now();
        let exited = exits_within(pid, Duration::from_millis(300));
        let waited = begun.elapsed();
        // SAFETY: plain integers; this test's own child. Never leave it running.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        let later = exits_within(pid, Duration::from_secs(10));
        let class = reap_with_rusage(pid).map(|(class, _)| class);
        // Asked once more after the reap: this pid is no child of ours now.
        let after = exits_within(pid, Duration::ZERO);
        assert_eq!(exited, ExitWait::NotYet, "a live child has not exited");
        assert_eq!(
            later,
            ExitWait::Unreaped,
            "a killed child is left to be reaped"
        );
        assert_eq!(
            after,
            ExitWait::NotOurs,
            "a reaped child has no zombie left to reap"
        );
        assert!(waited < Duration::from_secs(5), "waited {waited:?}");
        assert_eq!(
            class.unwrap(),
            ExitClass::Signaled {
                signal: 9,
                core_dumped: false
            }
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_sample_reads_this_live_process() {
        let sample = proc_status_sample(std::process::id()).expect("/proc for self");

        assert!(
            sample.rss_bytes.unwrap_or(0) > 0,
            "a live process has an RSS"
        );
        assert!(sample.threads.unwrap_or(0) > 0);
        assert!(sample.fds.unwrap_or(0) > 0);
    }

    #[test]
    fn proc_sample_is_none_for_an_impossible_pid() {
        // Above /proc/sys/kernel/pid_max on every supported host.
        assert!(proc_status_sample(u32::MAX).is_none());
    }

    #[test]
    fn waiting_on_a_process_that_is_not_our_child_names_it() {
        // pid 1 is never a child of this process.
        assert!(matches!(
            wait_nowait(1),
            Err(ReapError::NoSuchChild { pid: 1 })
        ));
    }

    #[test]
    fn becoming_a_subreaper_is_idempotent() {
        become_subreaper().unwrap();
        become_subreaper().unwrap();
    }

    #[test]
    fn kib_fields_become_bytes() {
        assert_eq!(kib_value("1234 kB"), Some(1_263_616));
        assert_eq!(kib_value("0 kB"), Some(0));
        assert_eq!(kib_value("unlimited"), None);
    }
}
