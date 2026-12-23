//! ark-supervisor — the I/O half of the elohim compute envelope (tevah).
//!
//! Spec: genesis/docs/superpowers/specs/2026-09-02-compute-envelope-tevah-design.md §6, §8.
//! I/O lives here and nothing else does: the pure decisions are `ark_core`'s, and
//! there is no network in this crate (no swarm, no HTTP, no DHT).

/// Says one formatted line to ark's operator through [`driver::say`]. ark's own code uses this and
/// never `eprintln!`, which panics when standard error cannot be written.
#[macro_export]
macro_rules! say {
    ($($line:tt)*) => {
        $crate::driver::say(&format!($($line)*))
    };
}

pub mod admission;
pub mod driver;
/// The bounding driver. On Linux it puts each bounded child in its own cgroup leaf; elsewhere it
/// is [`unbounded::UnboundedDriver`], which bounds nothing and says so (tier `None`).
#[cfg(target_os = "linux")]
pub mod enforce;
#[cfg(not(target_os = "linux"))]
pub mod enforce {
    //! No cgroups on this platform: the bounding driver is the honest stub.
    pub use crate::unbounded::UnboundedDriver as BoundingDriver;
}
pub mod host;
pub mod native;
pub mod pipes;
pub mod reaper;
pub mod spool;
pub mod supervisor;
pub mod unbounded;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod x86;

// Re-exports are uncommented by the task that fills each module.
pub use driver::{Driver, DriverError, Fingerprint, Settled, Started};
pub use native::{sha256_file, NativeDriver};
pub use pipes::{spawn_line_reader, StreamTap};
pub use reaper::{
    become_subreaper, default_sigchld, proc_status_sample, reap_with_rusage, wait_nowait,
    ReapError, WaitEvent,
};
pub use spool::{Spool, SpoolError, WitnessSummary};
pub use supervisor::{RunOutcome, Supervisor, SupervisorError, SystemClock};
