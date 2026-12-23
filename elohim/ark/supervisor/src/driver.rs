//! The driver seam: how one declared child is started, signalled, and measured.
//!
//! A driver is the only place in the envelope that turns a declaration into a running
//! process, so it is also the only place that can promise the artifact it started is the
//! artifact the manifest pinned (spec §12 item 7). S0 ships exactly one implementation,
//! [`crate::native::NativeDriver`]; the trait exists so `wasm` and `delegated` kinds arrive
//! later without the supervision loop learning anything new.

use std::{
    io::{self, Write as _},
    path::PathBuf,
    process::{ChildStderr, ChildStdout},
};

use ark_core::{
    berth::Berth,
    enforce::{meets, Breach, Enforcement, NoLeaf},
    exit::ExitClass,
    limits::LimitChain,
    manifest::{ChildSpec, ProcessKind},
    passport::EffectiveTier,
    sample::ProcessSample,
    shed::{Pressure, PressureUnknown},
};

/// Host facts a driver reports about the machine it launches into.
///
/// These are read, never declared: a manifest says what should run, and a fingerprint says
/// what the host will actually enforce while it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Fingerprint {
    /// The host's kernel hostname.
    pub hostname: String,
    /// The running kernel release.
    pub kernel: String,
    /// Whether this process may write its OWN cgroup-v2 level (the leaf `/proc/self/cgroup`
    /// names) and that level's `cgroup.subtree_control`.
    ///
    /// Probed read-only with `access(W_OK)`: a capability observed, not a limit applied.
    pub cgroup_v2_delegated: bool,
    /// The enforcement tier the host offers.
    ///
    /// [`EffectiveTier::None`] in S0: the envelope declares limits and witnesses deaths, and
    /// enforces nothing yet.
    pub effective_tier: EffectiveTier,
    /// The limit chain this process answers to: hard, boundaries leaf to root, governing.
    ///
    /// Device-private and ephemeral: sensed on every fingerprint, never persisted, and never
    /// carried into the passport (a cgroup path carries a uid and session names). It is
    /// observation, not enforcement: `effective_tier` stays `None`.
    pub limits: LimitChain,
}

/// A child that is running, together with what was verified before it started.
///
/// The pipes are moved out of the `std::process::Child` and the handle is dropped, because
/// the reaper — not `Child::wait` — owns every death in this crate: a `Child` that reaped
/// itself would consume the exit status the witness is made of.
#[derive(Debug)]
pub struct Started {
    /// The child's operating-system process identifier.
    pub pid: u32,
    /// The child's standard-output pipe.
    pub stdout: ChildStdout,
    /// The child's standard-error pipe.
    pub stderr: ChildStderr,
    /// The lowercase hexadecimal SHA-256 of the bytes actually executed.
    pub artifact_sha256: String,
    /// The local path the artifact was resolved to.
    pub artifact_path: PathBuf,
    /// Wall-clock spawn time in milliseconds since the Unix epoch.
    pub started_at_epoch_ms: u64,
    /// What a bounding driver achieved for this child; `None` when no bound was declared or the
    /// driver bounds nothing (the native driver).
    pub enforcement: Option<Enforcement>,
}

/// What a driver learned about a death after it was reaped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settled {
    /// The exit class, promoted to [`ExitClass::OomKilled`] when the child's own leaf counted an
    /// out-of-memory kill at its death.
    pub class: ExitClass,
    /// What the child's leaf counted over its life, when anything was counted.
    pub breach: Option<Breach>,
    /// BC4: how the child's leaf ended.
    pub leaf: LeafEnd,
}

/// Bound on each of helper reaping and cgroup removal.
pub(crate) const LEAF_DRAIN: std::time::Duration = std::time::Duration::from_secs(2);

/// BC4: how a dead child's leaf ended, once the driver settled it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeafEnd {
    /// The child had no leaf: its stop reached its pid and its process group only, so a
    /// descendant that left the group may outlive it.
    #[default]
    NoLeaf,
    /// Whatever remained in the leaf was killed with the leaf's own `cgroup.kill` (never a walk of
    /// pids), and the leaf was removed: nothing the child started runs on.
    Emptied,
    /// The leaf disappeared before removal. Its contents could not be verified.
    Gone,
    /// The leaf could not be removed: something may still run in it.
    Left,
}

/// What one periodic look at a running child's bound changed: the enforcement is lower than it
/// was, and why. A look that changed nothing (no drift, or a changed knob put back and read back
/// as written) returns no `Recheck`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recheck {
    /// The child's enforcement now, never above what it was ([`ark_core::drift::lower_for`]).
    pub enforcement: Enforcement,
    /// Why the bound stopped holding (a knob that could not be put back or was contested, the
    /// leaf gone, the child seen outside it). Each lowered resource carries its own reason in
    /// `enforcement`; this one is the reason of the loss that took the tier below the child's
    /// required tier ([`ark_core::drift::deciding_cause`]), and so a withdrawal's `why`.
    pub why: NoLeaf,
}

/// The seam between a declared child and a running one.
///
/// `Send + Sync` is part of the seam, not an implementation detail: the supervisor gives each
/// supervised process its own thread and every one of them reaches the same driver, so a
/// `Box<dyn Driver>` (or `Arc<dyn Driver>`) has to cross thread boundaries and be shared while
/// it is there. A driver that needed a lock to be shared would push that lock into the
/// supervision loop, where a slow `start` on one child would stall every other child's death.
pub trait Driver: Send + Sync {
    /// Reports what this host is and what it will enforce.
    fn fingerprint(&self) -> Fingerprint;

    /// Observe compatibility for this driver's execution host. Unknown drivers
    /// report no known axes; native observation is provided by NativeDriver.
    fn provides(&self) -> host_contract::Provides {
        host_contract::Provides::default()
    }

    /// Verifies the artifact and starts the child, or refuses without spawning anything.
    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError>;

    /// Sends a signal to a running child.
    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError>;

    /// Samples a live child's resource use; `None` when the process is gone or unreadable.
    fn stats(&self, pid: u32) -> Option<ProcessSample>;

    /// Hash the executable the kernel currently associates with this child.
    /// Absence is unsupported or unreadable, never the pre-spawn artifact hash.
    /// The caller must still own the unreaped child to prevent PID reuse.
    fn running_artifact_sha256(&self, _pid: u32) -> Option<String> {
        None
    }

    /// Look once at a running child's bound, as the supervisor's watch does on its tick: put back
    /// a knob that changed in a leaf that still exists, and lower the enforcement where the bound
    /// no longer holds. `Some` only when the enforcement was lowered by this look. The caller
    /// must still own the unreaped child, so `pid` names no other process. The default bounds
    /// nothing, so it has nothing to look at.
    fn recheck(&self, _pid: u32) -> Option<Recheck> {
        None
    }

    /// Consume a known death with the driver's record for that incarnation.
    fn reap_and_settle(
        &self,
        pid: u32,
    ) -> Result<(Settled, ProcessSample), crate::reaper::ReapError> {
        let (class, sample) = crate::reaper::reap_with_rusage(pid)?;
        Ok((self.settle(pid, class), sample))
    }

    /// Called once a child's death has been reaped: reads what the child's own leaf counted and
    /// releases what the driver held for it (the leaf, when it can be removed). The default
    /// bounds nothing, so it returns the class unchanged.
    fn settle(&self, _pid: u32, class: ExitClass) -> Settled {
        Settled {
            class,
            breach: None,
            leaf: LeafEnd::NoLeaf,
        }
    }

    /// One reading of memory pressure at the level that governs this device's memory, for the
    /// supervisor's single pressure step. The default senses nothing: a stand-in driver never
    /// reads the host it is not running on, so nothing is shed under it.
    fn memory_pressure(&self) -> Pressure {
        Pressure::Unknown(PressureUnknown::NotSensed)
    }
}

/// Memory pressure on the running host, read through the one reader
/// (`elohim_device_runtime::limits`): the committed measure at the governing level, against the
/// governing memory limit. The drivers that run children on this host answer
/// [`Driver::memory_pressure`] with it.
pub fn sense_memory_pressure() -> Pressure {
    let chain = elohim_device_runtime::limits::sense();
    let committed = elohim_device_runtime::limits::sense_committed(&chain);
    ark_core::shed::pressure(chain.governing.memory.as_ref(), committed)
}

/// A refusal or failure on the path from declaration to running process.
#[derive(thiserror::Error, Debug)]
pub enum DriverError {
    /// The child declares an execution model this driver does not implement.
    #[error("unsupported process kind: {0:?}")]
    UnsupportedKind(ProcessKind),
    /// The child names a mutable channel, which S0 cannot resolve to bytes.
    #[error("artifact channel {channel_id} is unresolved in S0; pin the artifact by digest")]
    ChannelUnresolvedInS0 {
        /// The declared channel identifier.
        channel_id: String,
    },
    /// The artifact could not be resolved to readable bytes.
    ///
    /// An empty path means the berth carried no `artifacts` entry for this child at all; a
    /// non-empty path means the entry exists and the file does not.
    #[error("artifact missing: {0:?}")]
    ArtifactMissing(PathBuf),
    /// The bytes on disk are not the bytes the manifest pinned.
    ///
    /// This is a refusal, never a warning: the passport hashes what it runs, so a mismatch
    /// ends the spawn (exit 66) rather than starting an unknown artifact.
    #[error("artifact {path:?} hashes to {actual}, manifest pinned {expected}")]
    ArtifactHashMismatch {
        /// The digest the manifest pinned.
        expected: String,
        /// The digest of the bytes on disk.
        actual: String,
        /// The resolved artifact path.
        path: PathBuf,
    },
    /// An argv or environment template could not be resolved against the berth.
    #[error("template: {0}")]
    Template(String),
    /// The child could not be spawned, or its pipes could not be set up.
    #[error("spawn: {0}")]
    Spawn(String),
    /// A signal could not be delivered.
    #[error("signal: {0}")]
    Signal(String),
    /// The child requires an enforcement tier this host did not achieve, so it was not started.
    /// Never weaker in silence: the achieved tier and why are carried for the record.
    #[error("not started: {}", .0.summary())]
    TierRefused(Box<Enforcement>),
    /// A declared figure the kernel cannot hold; the child is not started.
    #[error("not started: {0}")]
    Unexpressible(String),
}

/// The one requirement check every driver makes before it launches anything: `Ok` with the
/// enforcement when the achieved tier meets `required` (or nothing is required), otherwise
/// [`DriverError::TierRefused`] carrying the enforcement with the requirement it missed.
///
/// # Errors
///
/// [`DriverError::TierRefused`] when the achieved tier is below the requirement.
pub fn require_tier(
    required: Option<&EffectiveTier>,
    mut enforcement: Enforcement,
) -> Result<Enforcement, DriverError> {
    match required {
        Some(required) if !meets(&enforcement.tier, required) => {
            enforcement.refused_below = Some(required.clone());
            Err(DriverError::TierRefused(Box::new(enforcement)))
        }
        _ => Ok(enforcement),
    }
}

/// Lines kept for a test that asserts what ark said; `None` (nothing kept) unless a test asked.
static SAID: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(None);

#[cfg(test)]
thread_local! {
    /// What this thread said, for a unit test that runs the code on its own thread.
    static SAID_HERE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Print one line of what ark says to its operator (standard error). A test may also keep it:
/// see [`keep_said`]. Nothing is kept outside a test.
///
/// A line that cannot be written (ark's log on a full disk) is lost and nothing else: a panic here
/// would end the supervision that said it.
pub fn say(line: &str) {
    let _ = writeln!(io::stderr(), "{line}");
    #[cfg(test)]
    SAID_HERE.with(|said| said.borrow_mut().push(line.to_string()));
    if let Some(kept) = SAID
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .as_mut()
    {
        kept.push(line.to_string());
    }
}

/// Start keeping every line [`say`] prints, in this process, for a test that asserts on them
/// (an integration test, whose supervision threads are not its own). Never called by ark.
pub fn keep_said() {
    SAID.lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .get_or_insert_with(Vec::new);
}

/// The lines kept since [`keep_said`]; empty when nothing asked to keep them.
pub fn said() -> Vec<String> {
    SAID.lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
        .unwrap_or_default()
}

/// What this thread said (unit tests only).
#[cfg(test)]
pub(crate) fn said_here() -> Vec<String> {
    SAID_HERE.with(|said| said.borrow().clone())
}

#[cfg(test)]
mod tests {
    use ark_core::enforce::{unbounded, ChildBound, NotApplied};

    use super::*;

    /// A required tier this build does not know is never met, whatever the driver achieved, and
    /// `require_tier` refuses it with no special case of its own (`meets` carries the rule).
    #[test]
    fn a_required_unknown_tier_is_refused_at_every_achieved_tier() {
        for achieved in [
            EffectiveTier::Enforced,
            EffectiveTier::Bounded,
            EffectiveTier::Delegated,
            EffectiveTier::Intrinsic,
            EffectiveTier::None,
            EffectiveTier::Unknown,
        ] {
            let mut enforcement = unbounded(&ChildBound::default(), NotApplied::NoBoundingDriver);
            enforcement.tier = achieved.clone();
            match require_tier(Some(&EffectiveTier::Unknown), enforcement) {
                Err(DriverError::TierRefused(refused)) => {
                    assert_eq!(refused.refused_below, Some(EffectiveTier::Unknown));
                }
                other => panic!("achieved {achieved:?} met a required Unknown: {other:?}"),
            }
        }
    }
}
