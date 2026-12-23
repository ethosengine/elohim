//! The bounding driver: each child ark starts runs inside its declared bound, and ark says
//! truthfully how strongly (Linux; [`crate::unbounded`] stands in elsewhere).
//!
//! Every decision is pure and lives in [`ark_core::enforce`]; this module does the file and
//! syscall work and reports what happened back to those decisions.
//!
//! # Leaf layout
//!
//! ```text
//! <own>                         the cgroup ark was launched in (a delegated scope or service)
//! ├── ark-<berth>-supervisor    ark itself, moved here first (the no-internal-process rule)
//! ├── ark-<berth>-<run>-<child>-<n>  one leaf per bounded child start, beside the supervisor
//! └── …
//! ```
//!
//! cgroup v2 forbids a non-root cgroup from holding processes and enabling controllers for its
//! children at once. So ark first moves ITSELF into `<own>/ark-<berth>-supervisor`, then enables
//! the controllers it needs in `<own>/cgroup.subtree_control`, then creates a leaf per child
//! beside its own. `<berth>` is the first 12 hex of the SHA-256 of the berth's data root, so two
//! berths never mistake each other's leaves; `<run>` is 12 hex from the kernel's random source,
//! fresh per run, so two runs of one berth never share a leaf name; `<n>` is a per-driver counter.
//!
//! # The berth's lock
//!
//! [`Enclosure::establish`] takes a [`BerthLock`]: an exclusive [`Flock`] on
//! `<data_root>/ark/enclosure/enclosure.lock`, which only [`BerthLock::take`] makes. A lock that is not this
//! berth's (another data root, or another file) touches nothing ([`NoLeaf::NoBerthLock`]), and
//! [`Enclosure::sense`] without one refuses the same way. The enclosure holds the lock for its
//! life. Holding it proves no other ark of this berth is alive, so leaves of this berth from an
//! earlier run are a dead ark's: each is killed (`cgroup.kill`), removed, and counted
//! ([`Enclosure::stale_killed`], [`Enclosure::stale_removed`], [`Enclosure::stale_left`]). A
//! process in this berth's supervisor leaf other than this one makes the cgroup
//! [`NoLeaf::Shared`]. The lock is private to this user: its own directory `enclosure/` is 0700
//! and its file 0600, neither is followed through a symlink, and either owned by another user is
//! refused. `<data_root>/ark/` itself is also the spool and log root, read by an ingester that
//! may run under another uid or group, and may be a symlink to a volume: taking the lock never
//! changes its mode and never refuses it for its owner or for being a symlink.
//!
//! # Stopping and death take the whole leaf
//!
//! A SIGKILL for a child with a leaf is a write of `1` to the leaf's `cgroup.kill`, which no
//! process of the leaf escapes by forking or by leaving the process group, AND a SIGKILL to the
//! child's pid, because a child that walked out of its leaf is not in it. Any other signal (a
//! stop's first signal) goes to the child's process group while the child still leads it; a
//! child that left its group is signalled directly (and the group it left, if any remains). The
//! supervisor's SIGKILL after the grace period then reaches the leaf and the pid. When the child
//! itself has exited, what is left is judged over the leaf's whole subtree: the leaf's
//! `cgroup.events` `populated` covers cgroups the child made below it (a nested ark does), so
//! anything still there is killed with `cgroup.kill`, the witness's `breach` carries how many
//! processes of the subtree remained (`remained`), and the leaf is removed depth-first, its
//! sub-cgroups before it. Draining a leaf never holds the enclosure's lock.
//! [`Enclosure::release`] disables nothing and moves nothing while any leaf of this berth holds a
//! process, and says how many do; after an enable that failed part-way, it disables exactly the
//! controllers `cgroup.subtree_control` lists.
//!
//! Known limits, not fixed: a child can move another process of the same user into its own leaf
//! (cgroup delegation allows it), and ark's kill of that leaf then takes that process too; and a
//! process of the same user can join the child's process group and so receive its stop signal;
//! and a child can build a cgroup tree inside its leaf so deep or so wide that ark's path-based,
//! depth-first removal fails, the leaf is kept, and [`Enclosure::release`] refuses while it holds
//! a process.
//! Under [`Confinement::Cooperative`](ark_core::enforce::Confinement) drift and counts show what
//! happened in the leaf; they cannot prove the child stayed within its bound, nor be attributed
//! to the child.
//!
//! # Dedicated or shared
//!
//! ark only reorganises a cgroup that is its own. [`Enclosure::establish`] treats `<own>` as
//! dedicated only when ALL of these hold, and otherwise touches nothing and records why:
//!
//! 1. `<own>/cgroup.procs` lists exactly one process, this one ([`NoLeaf::Shared`] otherwise:
//!    a shared terminal scope holds the shell and its siblings, which ark did not start and
//!    must not move);
//! 2. every child cgroup of `<own>` is named `ark-<berth>-…` ([`NoLeaf::ForeignChildren`]);
//! 3. `<own>` is a domain cgroup ([`NoLeaf::NotDomain`]);
//! 4. this process may write `<own>`, its `cgroup.procs` and its `cgroup.subtree_control`
//!    ([`NoLeaf::NotWritable`]: the cgroup was not delegated).
//!
//! The dedicated scope is the launcher's to make (`systemd-run --user --scope -p Delegate=yes`, or a
//! unit with `Delegate=yes`); ark never asks for one and never writes outside `<own>`.
//!
//! # Joining before exec
//!
//! The parent opens the leaf's `cgroup.procs` (close-on-exec) before it forks. In the forked
//! child, before `execve`, a `pre_exec` hook writes `0` to that descriptor, which moves the
//! calling process into the leaf, so the program's first instruction and first allocation are
//! already charged to the leaf. `clone3(CLONE_INTO_CGROUP)` would do the same in one syscall but
//! needs a hand-rolled spawn; the pre-exec write keeps `std::process::Command`, its pipes and
//! its error reporting, and costs only the few pages the forked copy touches before the write
//! (which are charged to the supervisor leaf). The same hook calls `setpgid(0, 0)` and sets the
//! parent-death signal to SIGKILL, checking the parent is still alive after setting it, so a dead
//! ark leaves no orphan of a bounded child. The parent-death signal fires when the THREAD that
//! forked exits; the supervisor spawns from the child's own supervision thread. That thread
//! outlives the child, except when its supervision returns an error (a record that could not be
//! written): then the kernel kills a bounded child at once. Children that declare no bound are
//! started exactly as before: no leaf, no process group, no parent-death signal.
//!
//! # Knob order
//!
//! `memory.high` (31/32 of the ceiling), `memory.max`, `memory.swap.max` = 0, `memory.oom.group`
//! (1 unless the child declared `oom_group: false`), `pids.max`, `cpu.weight` (from the share),
//! and `cpu.max` only when a hard figure is declared. Swap is closed because the bound is the
//! child's whole memory: with swap open a child over its ceiling pages out instead of being
//! stopped, and the bound becomes a slowdown that no counter names. Each write is read back;
//! a figure nobody declared is never written ([`plan_writes`]).
//!
//! # The tier, from what happened
//!
//! Per declared resource ([`decide_tier`] takes the lowest):
//!
//! | how the resource holds                                                                     | tier      |
//! |--------------------------------------------------------------------------------------------|-----------|
//! | every knob written and read back in the child's leaf                                       | Enforced  |
//! | memory by the data rlimit; a share by the nice ark applies                                 | Bounded   |
//! | a share by the inherited nice (`Applied::Inherited`): read, above 0, at least the target   | Bounded   |
//! | only an outer enforcer's limit over the whole group                                        | Delegated |
//! | nothing (pids or a cpu ceiling with no leaf and no outer)                                  | None      |
//! | a share whose inherited nice could not be read (`NiceUnreadable`)                          | None      |
//! | a share at or above the default weight, ark at the default (`ShareAtOrAboveDefaultWeight`) | None      |
//!
//! The memory fallback is a per-process ceiling on private data (`RLIMIT_DATA`): it does not
//! cover the child's tree, shared memory, tmpfs or page cache. A cpu share is always recorded as
//! a share (`CpuShare`), in the leaf (`cpu.weight`) and the fallback (nice) alike, and is never a
//! ceiling; only `CpuCeiling` (`cpu.max`) is. Nice is applied only when it is above the nice the
//! child would inherit anyway (an unprivileged process cannot raise its priority); otherwise the
//! record says `not_applied: inherited`. A figure the kernel cannot express (memory below one
//! page, a cpu ceiling below the minimum quota) is refused with its reason, never raised. Where
//! `memory.swap.max` does not exist and the machine has no swap (`SwapTotal` 0, read here), the
//! swap knob counts as satisfied and the record notes it.
//!
//! A resource whose controller is not enabled for ark's leaves, or whose knob was refused or
//! read back wrong, falls back as if there were no leaf, and its record says why. A leaf that
//! would hold no resource is removed rather than joined. The tier is a floor: knobs that applied
//! still bind when a sibling knob failed, so the child may be held more strongly than it says,
//! never less.
//!
//! # Never silently weaker
//!
//! When the child requires a tier (`ProcessQuota::require_tier`) and the achieved tier is lower,
//! the child is not started: its leaf is removed and [`DriverError::TierRefused`] carries the
//! achieved [`Enforcement`], which the supervisor writes to the passport and prints. The check is
//! [`crate::driver::require_tier`], the one every driver calls before it launches: the native
//! driver (tier None) refuses any requirement above None, and this driver checks a child that
//! declares no figure before handing it to the native path. A manifest that requires a tier above
//! None and declares no figure is refused at validation, and a manifest carrying `require_tier`
//! must be schema 2, which an ark that predates the field refuses.
//!
//! # Breach
//!
//! The leaf's `memory.events` (`oom_kill`, `oom_group_kill`, `oom`, `high`),
//! `memory.events.local` (`oom`) and `pids.events` (`max`) are read when the leaf is made and
//! again after the child is reaped. [`classify_exit`] turns a SIGKILL into
//! [`ExitClass::OomKilled`] with a quota kill naming the resource, the ceiling and the tier only
//! when the leaf's OWN `memory.max` raised the out-of-memory event (its local `oom` count moved;
//! where `memory.events.local` is absent the hierarchical `oom` count stands in, which a child's
//! own sub-cgroups could also move) and ark did not send that SIGKILL itself. A kill by an outer
//! or machine limit keeps its counts on the witness's `breach` with no `killed` and
//! `oom_cause: not_leaf_bound`. When `memory.max` held and another memory knob was refused, a kill
//! by `memory.max` is still witnessed, at the lower tier the child achieved. The `high` delta
//! (throttling over `memory.high`) is carried as `high_events`.
//! Below Enforced no counter exists: a child over its data rlimit sees an allocation fail and
//! exits however it exits, and that is not called a quota kill.
//!
//! # Cooperative, and drift
//!
//! Every leaf this driver makes is [`Confinement::Cooperative`], and the printed line says "in
//! its own leaf (cooperative)". The child runs as ark's own uid and sees the cgroup tree, so it
//! can raise its own leaf's knobs and write itself into another cgroup ark's uid may write. The
//! bound holds against a child that does not try to leave it, and no further.
//!
//! Known limit: work a child starts through the service manager or a container runtime (a
//! transient scope from `systemd-run`, a rootless container, a bus-activated service) is placed
//! by that manager outside the leaf and is not bounded, stopped or counted by it.
//!
//! While a bounded child runs, the supervisor looks at its leaf on a fixed tick
//! ([`BoundingDriver`]'s `recheck`, every two seconds, from the child's own supervision thread
//! while the child is unreaped, so its pid names no other process). Every decision is
//! [`ark_core::drift`]'s. A knob that changed in a leaf that still exists is written again as it
//! was at start and read back; the tier stays while the read-back matches. The first put-back of
//! each knob is printed, and the count at settle. A knob that cannot be put back lowers the
//! resource it held to [`NotApplied::LostWhileRunning`]; a leaf that is gone
//! ([`NoLeaf::LeafGone`]) or a child seen outside it ([`NoLeaf::LeftLeaf`], from
//! `/proc/<pid>/cgroup`; an unreadable membership is never taken as having left) lowers everything
//! the leaf held. Only a read that fails with "not found" makes a leaf gone: a look whose read
//! failed for any other reason (too many open files, out of memory) is unknown, lowers nothing,
//! is printed the first time for the child and is counted at settle. Each resource lowered in a
//! look records the reason that lowered it ([`ark_core::drift::lower_each`]), and the lowering's
//! one reason (a withdrawal's) is the loss that took the tier below the requirement
//! ([`ark_core::drift::deciding_cause`]). A lowering is printed in one line, never raises a tier, and is sticky for the child's run: a
//! lowered memory bound no longer makes a later kill a quota kill. A child that required a tier
//! and lost it is withdrawn by the supervisor. At settle every knob write that still held is
//! re-read and every drift seen while the child ran is named ([`Drift::KnobChanged`],
//! [`Drift::LeafGone`], [`Drift::LeftLeaf`]); drift is recorded as kinds on the witness's
//! `breach` and printed. Between ticks a child can leave and return unseen.
//!
//! A guest (code run on behalf of someone ark does not trust to cooperate) is admitted only at
//! Enforced AND [`Confinement::Isolated`] ([`Enforcement::admits_guest`]). Isolated needs a
//! different uid, or a user namespace plus a cgroup namespace rooted at the leaf with the tree
//! above hidden; a default pids bound; and a private, size-capped tmpfs. Nothing here provides it.
//!
//! # Failure handling
//!
//! Anything that fails while establishing the enclosure leaves the enclosure not delegated, with
//! the reason, and every child falls back. A leaf that cannot be created falls back the same way.
//! A failure in the pre-exec hook (the join, the process group, the parent check, the rlimit,
//! nice) fails the spawn: nothing ran, the leaf is removed and the error is returned.
//!
//! # Cleanup
//!
//! After a child is reaped its leaf is removed once `cgroup.events` reads `populated 0` (polled
//! for up to two seconds, for descendants still exiting); a leaf that cannot be removed is
//! printed, never left in silence, and stays for the next start. Under the berth's lock ark kills,
//! removes and counts the leaves a dead ark of the same berth left (see "The berth's lock").
//! Every leaf ark makes is first written to the berth's private ledger
//! (`<data_root>/ark/enclosure/leaves`, beside the lock: 0600, owned by this user, never
//! followed through a symlink). A ledger that cannot be written does not refuse the leaf: the
//! child is bounded at its tier and the leaf is kept as not recorded. Ark says so once when
//! recording starts to fail, naming the leaf: if it dies, a later ark started in this same cgroup
//! clears that leaf as usual (leaves in the current scope need no ledger), and one started in
//! another cgroup cannot prove it this berth's and reports and leaves it. The next append that
//! works records every leaf that was missed, with one line. Past 64 lines an append compacts the
//! ledger, dropping only the leaves found missing. The ledger is opened relative to the enclosure directory the lock
//! was taken in, held open for the lock's life; ark narrows that directory to 0700 when it takes
//! the lock, and refuses the ledger if it is widened afterwards. When ark starts
//! in a different cgroup from the dead ark's (told by device and inode, never by string), it kills
//! and removes the dead ark's leaves in that old scope only when the lock, the enclosure path still
//! naming the held directory, the ledger (an absolute line under ark's cgroup2 mount, no `..`), a
//! cgroup2 scope, and this user's ownership of the old scope and the leaf all prove them this
//! berth's, and the leaf is neither ark's own cgroup nor an ancestor of it nor holds ark's pid; a
//! leaf with the berth's prefix the ledger does not list is printed and left, and the old scope
//! itself is never written.
//! The [`Enclosure`]'s drop releases it: while any leaf of this berth holds a process it disables
//! nothing and says so; otherwise it removes the empty leaves, disables only the controllers it
//! turned on itself (never one that was on when it arrived), moves ark back into `<own>` and
//! removes its supervisor leaf. A self-move that fails removes the supervisor leaf it made.
//!
//! # Privacy
//!
//! A cgroup path stays in this module. The passport entry and the death witness carry
//! [`Enforcement`] and [`ark_core::enforce::Breach`]: kinds, enforcers, figures and tiers.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
            process::CommandExt,
        },
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use ark_core::{
    berth::Berth,
    drift::{
        answer_drift, deciding_cause, is_contested, judge_drift, leaf_held, lower_each,
        DriftAnswer, LeafObservation, Membership, Presence,
    },
    enforce::{
        child_bound, classify_exit, decide_tier, event_count, fallback, outer_for, peak_over_bound,
        plan_writes, planned_memory_max, read_back_matches, swap_knob_satisfied, unbounded,
        unexpressible, weight_from_millis, Applied, BoundResource, Breach, CgroupKnob, ChildBound,
        Confinement, Drift, Enforcement, KnobNote, KnobWrite, LeafEvents, NoLeaf, NotApplied,
        ResourceEnforcement,
    },
    exit::ExitClass,
    limits::{BoundaryKind, CgroupState, LimitChain},
    manifest::{ChildSpec, RuntimeEnvelope},
    passport::EffectiveTier,
    sample::ProcessSample,
};
use elohim_device_runtime::flock::Flock;
use sha2::{Digest, Sha256};

use crate::{
    driver::{
        require_tier, say, Driver, DriverError, Fingerprint, LeafEnd, Recheck, Settled, Started,
    },
    native::{launch, NativeDriver},
};

use crate::driver::LEAF_DRAIN;

/// The controllers ark may enable for its leaves.
const CONTROLLERS: [&str; 3] = ["memory", "pids", "cpu"];

/// The cgroup files the enclosure touches, relative to `<own>`. Injectable so every write and
/// read-back is tested against a fixture directory.
pub trait CgroupFs: Send + Sync {
    /// Read a file's text.
    fn read(&self, rel: &Path) -> io::Result<String>;
    /// Write a value to an existing file in one write.
    fn write(&self, rel: &Path, value: &str) -> io::Result<()>;
    /// Create a cgroup.
    fn mkdir(&self, rel: &Path) -> io::Result<()>;
    /// Remove a cgroup.
    fn rmdir(&self, rel: &Path) -> io::Result<()>;
    /// The names of the child cgroups of a cgroup.
    fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>>;
    /// Whether this process may write the file or directory.
    fn writable(&self, rel: &Path) -> bool;
    /// Open a `cgroup.procs` for the pre-exec join, close-on-exec.
    fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd>;
    /// The cgroup a process is in, as `/proc/<pid>/cgroup` shows it; `None` when unreadable.
    fn membership(&self, pid: u32) -> Option<String> {
        cgroup_of(pid)
    }
    /// Where this cgroup is on the filesystem, for the berth's ledger of the leaves it makes;
    /// `None` when it cannot say, and then no leaf it makes is ledgered (and none is ever
    /// removed from another scope on its account).
    fn root(&self) -> Option<PathBuf> {
        None
    }
    /// The same kind of filesystem rooted at another cgroup directory (an old scope a dead ark
    /// of this berth ran in); `None` when this one cannot make it.
    fn open_at(&self, _root: &Path) -> Option<Box<dyn CgroupFs>> {
        None
    }
    /// Whether the absolute directory `abs` is on a cgroup2 filesystem; `false` when it cannot
    /// say, and then nothing there is touched on this berth's account.
    fn on_cgroup2(&self, _abs: &Path) -> bool {
        false
    }
    /// The cgroup2 mount this cgroup is on; `None` when it cannot say, and then no ledgered leaf
    /// outside the current scope is touched.
    fn mount(&self) -> Option<PathBuf> {
        None
    }
}

/// A [`CgroupFs`] rooted at a directory: `<own>` on the cgroup2 mount, or a fixture tree.
pub struct DirFs {
    root: PathBuf,
    fixture: bool,
}

impl DirFs {
    /// The real cgroup directory `<own>`.
    pub fn at(own: PathBuf) -> Self {
        Self {
            root: own,
            fixture: false,
        }
    }

    /// A fixture tree: `mkdir` also creates the files the kernel would populate.
    pub fn fixture(root: PathBuf) -> Self {
        Self {
            root,
            fixture: true,
        }
    }
}

impl DirFs {
    fn fixture_empty(dir: &Path) -> io::Result<()> {
        fs::write(dir.join("cgroup.procs"), "")?;
        fs::write(dir.join("cgroup.events"), "populated 0\nfrozen 0\n")?;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                Self::fixture_empty(&entry.path())?;
            }
        }
        Ok(())
    }

    fn fixture_unlist(&self, dir: &Path, pid: &str) -> io::Result<()> {
        let procs = dir.join("cgroup.procs");
        if let Ok(text) = fs::read_to_string(&procs) {
            let kept: Vec<&str> = text.split_whitespace().filter(|p| *p != pid).collect();
            fs::write(&procs, kept.join("\n"))?;
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                self.fixture_unlist(&entry.path(), pid)?;
            }
        }
        Ok(())
    }
}

impl CgroupFs for DirFs {
    fn read(&self, rel: &Path) -> io::Result<String> {
        fs::read_to_string(self.root.join(rel))
    }

    fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
        if self.fixture && rel.ends_with("cgroup.procs") {
            // The kernel moves a process: it leaves every other cgroup of the tree.
            self.fixture_unlist(&self.root, value.trim())?;
        }
        if self.fixture && rel.ends_with("cgroup.kill") && value.trim() == "1" {
            // The kernel kills every process of the cgroup and its descendants: the subtree
            // empties.
            Self::fixture_empty(&self.root.join(rel.parent().unwrap_or(Path::new(""))))?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(self.root.join(rel))?;
        file.write_all(value.as_bytes())
    }

    fn mkdir(&self, rel: &Path) -> io::Result<()> {
        let dir = self.root.join(rel);
        fs::create_dir(&dir)?;
        if self.fixture {
            for (file, text) in [
                ("cgroup.procs", ""),
                ("cgroup.kill", ""),
                ("cgroup.events", "populated 0\nfrozen 0\n"),
                ("cgroup.type", "domain\n"),
                (
                    "memory.events",
                    "low 0\nhigh 0\nmax 0\noom 0\noom_kill 0\noom_group_kill 0\n",
                ),
                (
                    "memory.events.local",
                    "low 0\nhigh 0\nmax 0\noom 0\noom_kill 0\noom_group_kill 0\n",
                ),
                ("pids.events", "max 0\n"),
                ("memory.high", "max\n"),
                ("memory.max", "max\n"),
                ("memory.swap.max", "max\n"),
                ("memory.oom.group", "0\n"),
                ("pids.max", "max\n"),
                ("cpu.weight", "100\n"),
                ("cpu.max", "max 100000\n"),
            ] {
                fs::write(dir.join(file), text)?;
            }
        }
        Ok(())
    }

    fn rmdir(&self, rel: &Path) -> io::Result<()> {
        let dir = self.root.join(rel);
        if self.fixture {
            // A fixture directory holds the files `mkdir` populated; the kernel's would not.
            // The kernel refuses a cgroup with processes, or with child cgroups.
            let procs = fs::read_to_string(dir.join("cgroup.procs")).unwrap_or_default();
            let children = self.child_dirs(rel)?;
            if !procs.trim().is_empty() || !children.is_empty() {
                return Err(io::Error::from_raw_os_error(libc::EBUSY));
            }
            return fs::remove_dir_all(dir);
        }
        fs::remove_dir(dir)
    }

    fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.root.join(rel))? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                out.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        out.sort();
        Ok(out)
    }

    fn writable(&self, rel: &Path) -> bool {
        let path = self.root.join(rel);
        let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()) else {
            return false;
        };
        // SAFETY: `c_path` is a valid NUL-terminated string that outlives the call, and
        // `access` only reads it.
        unsafe { libc::access(c_path.as_ptr(), libc::W_OK) == 0 }
    }

    fn root(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }

    fn on_cgroup2(&self, abs: &Path) -> bool {
        // A fixture tree stands in for the cgroup2 mount.
        self.fixture || is_cgroup2(abs)
    }

    fn mount(&self) -> Option<PathBuf> {
        if self.fixture {
            // Every fixture scope is a directory under the temporary root.
            return Some(std::env::temp_dir());
        }
        cgroup2_mount_of(&self.root)
    }

    fn open_at(&self, root: &Path) -> Option<Box<dyn CgroupFs>> {
        Some(Box::new(Self {
            root: root.to_path_buf(),
            fixture: self.fixture,
        }))
    }

    fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_CLOEXEC)
            .open(self.root.join(rel))?;
        Ok(OwnedFd::from(file))
    }
}

/// ark's place in its own cgroup: whether it may make leaves, and with which controllers.
pub struct Enclosure {
    fs: Arc<dyn CgroupFs>,
    prefix: String,
    nonce: String,
    supervisor: Option<String>,
    enabled: BTreeSet<String>,
    // The controllers this ark turned on itself: the only ones release turns off.
    ours: BTreeSet<String>,
    not_delegated: Option<NoLeaf>,
    pid: u32,
    /// Ark's own cgroup as `/proc/<pid>/cgroup` shows it, learnt from where the self-move landed;
    /// the base of every child leaf's full path. `None` until established, or when unreadable: a
    /// child's membership is then not judged.
    own: Option<String>,
    stale_left: u32,
    stale_killed: u32,
    stale_removed: u32,
    /// Leaves with this berth's prefix in an old scope that the ledger does not list: left.
    unlisted_left: u32,
    /// Ledger lines dropped unread: relative, with a `..`, not under the cgroup mount ark is in,
    /// or not a leaf of this berth.
    ledger_dropped: u32,
    /// The berth's private ledger of the leaves it makes; `None` without the berth's lock.
    ledger: Option<Ledger>,
    /// The leaves this incarnation could not write to its ledger, oldest first. Non-empty while
    /// the ledger is failing; recorded (and emptied) by the next append that succeeds.
    unledgered: std::sync::Mutex<Vec<PathBuf>>,
    /// The uid an old scope and its leaves must be owned by before ark touches them.
    owner_uid: u32,
    // Held for the enclosure's life: no second ark of this berth establishes beside it.
    _lock: Option<BerthLock>,
}

/// Proof that the caller holds this berth's exclusive lock: an exclusive [`Flock`] on
/// `<data_root>/ark/enclosure/enclosure.lock`. The only way to make one is [`BerthLock::take`], so holding
/// one is the proof [`Enclosure::establish`] requires before it touches any cgroup.
#[derive(Debug)]
pub struct BerthLock {
    flock: Flock,
    data_root: PathBuf,
    /// The enclosure directory the lock file was opened in, held open for the lock's life: the
    /// berth's ledger is read and written relative to it, never through its path.
    dir: fs::File,
    /// That directory's path, only to check it still names the held directory.
    dir_path: PathBuf,
}

/// The berth's private ledger of the leaves it makes: one absolute cgroup directory per line, in
/// `<data_root>/ark/enclosure/leaves` beside the berth's lock. Each leaf is written here before it
/// is made, and an ark of this berth removes a leaf in an old scope only when this ledger lists
/// it. It is read and written relative to the enclosure directory the lock was taken in, held
/// open ([`BerthLock`]), never by re-resolving its path: an ark whose enclosure directory was
/// replaced under it keeps writing its own ledger and never another ark's. That directory must be
/// this user's. [`BerthLock::take`] narrows its mode to 0700 when ark starts, so the check made on
/// each ledger access (no group or other bits, or the ledger is refused with a line naming the
/// cure) fires only for a change made after that; the file is never followed through a symlink,
/// must be this user's, and is made 0600.
struct Ledger {
    /// The enclosure directory, held open.
    dir: fs::File,
    /// Its path: only to check it still names the held directory, and to name the cure.
    path: PathBuf,
}

impl Ledger {
    const FILE: &'static std::ffi::CStr = c"leaves";
    /// The line count past which an append compacts the ledger to the leaves that still exist.
    const COMPACT_AT: usize = 64;
    /// The rewrite's temporary file, renamed over [`Self::FILE`].
    const TEMP: &'static std::ffi::CStr = c"leaves.new";

    /// The ledger in the directory `lock` was taken in.
    fn held(lock: &BerthLock) -> io::Result<Self> {
        Ok(Self {
            dir: lock.dir.try_clone()?,
            path: lock.dir_path.clone(),
        })
    }

    /// The ledger of `data_root`'s berth, its directory opened by path (tests only: ark opens it
    /// through its lock).
    #[cfg(test)]
    fn of(data_root: &Path) -> Self {
        let path = data_root.join("ark").join("enclosure");
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&path)
            .expect("the enclosure directory exists");
        Self { dir, path }
    }

    /// Whether the enclosure directory's path no longer names the directory held open (it was
    /// replaced, moved, or cannot be read).
    fn replaced(&self) -> bool {
        match (fs::symlink_metadata(&self.path), self.dir.metadata()) {
            (Ok(named), Ok(held)) => named.dev() != held.dev() || named.ino() != held.ino(),
            _ => true,
        }
    }

    /// Refuse a held directory that is not this user's, or is open to group or other.
    fn check_dir(&self, me: u32) -> io::Result<()> {
        let meta = self.dir.metadata()?;
        refuse_unless_owned(&meta, me)?;
        let mode = meta.mode() & 0o7777;
        if mode & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "the berth's enclosure directory {} is open to group or other (mode {mode:o}); \
                     `chmod 700 {}` it",
                    self.path.display(),
                    self.path.display()
                ),
            ));
        }
        Ok(())
    }

    fn open(&self, flags: libc::c_int) -> io::Result<fs::File> {
        self.open_named(Self::FILE, flags)
    }

    fn open_named(&self, name: &std::ffi::CStr, flags: libc::c_int) -> io::Result<fs::File> {
        // SAFETY: geteuid has no preconditions.
        let me = unsafe { libc::geteuid() };
        self.check_dir(me)?;
        // SAFETY: a valid directory descriptor and a NUL-terminated name; the descriptor
        // returned is owned by the `File` made from it below and by nothing else.
        let fd = unsafe {
            libc::openat(
                self.dir.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a fresh, valid descriptor this function alone owns.
        let file = unsafe { fs::File::from_raw_fd(fd) };
        let meta = file.metadata()?;
        if !meta.file_type().is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the berth's leaf ledger is not a regular file",
            ));
        }
        refuse_unless_owned(&meta, me)?;
        Ok(file)
    }

    fn append(&self, leaf: &Path) -> io::Result<()> {
        let line = leaf
            .to_str()
            .filter(|text| !text.contains('\n'))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "a leaf path the ledger cannot hold",
                )
            })?;
        let mut file = self.open(libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT)?;
        file.write_all(format!("{line}\n").as_bytes())?;
        file.sync_data()?;
        drop(file);
        // Bounded growth: past the stated count, drop only the entries whose leaf is not found;
        // the one just written (made after this line) always stays. A stat that fails for any
        // other reason keeps its entry: the leaf may still exist. A compaction that fails leaves
        // the appended ledger as it is.
        let listed = self.read()?;
        if listed.len() > Self::COMPACT_AT {
            let kept: Vec<PathBuf> = listed
                .into_iter()
                .filter(|entry| entry == leaf || !not_found(entry))
                .collect();
            let _ = self.rewrite(&kept);
        }
        Ok(())
    }

    fn read(&self) -> io::Result<Vec<PathBuf>> {
        let mut text = String::new();
        match self.open(libc::O_RDONLY) {
            Ok(mut file) => {
                file.read_to_string(&mut text)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        }
        Ok(text
            .lines()
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect())
    }

    /// Replace the ledger with `kept`: written to a temporary file in the held directory, synced,
    /// renamed over the ledger and the directory synced, so an interrupted rewrite leaves the old
    /// ledger readable and complete.
    fn rewrite(&self, kept: &[PathBuf]) -> io::Result<()> {
        self.write_temp(kept)?;
        self.commit_temp()
    }

    /// [`Self::rewrite`] interrupted before the rename (tests only).
    #[cfg(test)]
    fn rewrite_stopping(&self, kept: &[PathBuf]) -> io::Result<()> {
        self.write_temp(kept)?;
        Err(io::Error::other("interrupted before the rename"))
    }

    /// The rewrite's first half: `kept` written to the temporary file in the held directory and
    /// synced.
    fn write_temp(&self, kept: &[PathBuf]) -> io::Result<()> {
        let mut file =
            self.open_named(Self::TEMP, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC)?;
        let mut text = String::new();
        for leaf in kept {
            if let Some(line) = leaf.to_str() {
                text.push_str(line);
                text.push('\n');
            }
        }
        file.write_all(text.as_bytes())?;
        file.sync_all()
    }

    /// The rewrite's second half: the temporary file renamed over the ledger, and the directory
    /// synced.
    fn commit_temp(&self) -> io::Result<()> {
        // SAFETY: a valid directory descriptor, twice, and two NUL-terminated names.
        let renamed = unsafe {
            libc::renameat(
                self.dir.as_raw_fd(),
                Self::TEMP.as_ptr(),
                self.dir.as_raw_fd(),
                Self::FILE.as_ptr(),
            )
        };
        if renamed != 0 {
            return Err(io::Error::last_os_error());
        }
        self.dir.sync_all()
    }
}

/// Whether `path` is known not to exist: its stat failed as not-found. Any other failure is not
/// knowledge that it is gone.
fn not_found(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

impl BerthLock {
    /// The lock file of a berth.
    pub fn path(berth: &Berth) -> PathBuf {
        berth
            .data_root
            .join("ark")
            .join("enclosure")
            .join("enclosure.lock")
    }

    /// Take this berth's exclusive lock without waiting; `None` when another holder has it (its
    /// pid is printed where `/proc/locks` gives it, never recorded).
    ///
    /// The lock is private to this user: its directory `<data_root>/ark/enclosure/` is made with
    /// mode 0700 and the lock file with 0600 (and narrowed to those when this user's and wider),
    /// neither is followed through a symlink, and either one owned by another user is refused.
    /// `<data_root>/ark/` (the spool and log root) is made when absent and otherwise left as it
    /// is: its mode, its owner and whether it is a symlink are never checked or changed.
    ///
    /// # Errors
    ///
    /// The lock directory or file could not be opened or made, is a symlink or not of its kind,
    /// is not owned by this user, or the lock call failed for a reason other than contention.
    pub fn take(berth: &Berth) -> io::Result<Option<Self>> {
        // SAFETY: geteuid has no preconditions.
        let me = unsafe { libc::geteuid() };
        let path = Self::path(berth);
        let dir = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(dir.parent().unwrap_or(Path::new(".")))?;
        // The lock file, the ledger and the check that the path still names this directory all
        // hang off the one descriptor opened below.
        match fs::DirBuilder::new().mode(0o700).create(dir) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        // The directory through a descriptor, never through a symlink: what is checked is what
        // the lock file is opened in.
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(dir)?;
        let meta = dir.metadata()?;
        refuse_unless_owned(&meta, me)?;
        if meta.mode() & 0o7777 != 0o700 {
            dir.set_permissions(fs::Permissions::from_mode(0o700))?;
        }
        // SAFETY: a valid directory descriptor and a NUL-terminated name; the descriptor
        // returned is owned by the `File` made from it below and by nothing else.
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                c"enclosure.lock".as_ptr(),
                libc::O_RDWR | libc::O_CREAT | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a fresh, valid descriptor this function alone owns.
        let file = unsafe { fs::File::from_raw_fd(fd) };
        let meta = file.metadata()?;
        if !meta.file_type().is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the berth's lock file is not a regular file",
            ));
        }
        refuse_unless_owned(&meta, me)?;
        if meta.mode() & 0o7777 != 0o600 {
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        match Flock::try_exclusive(file)? {
            Ok(flock) => Ok(Some(Self {
                flock,
                data_root: berth.data_root.clone(),
                dir,
                dir_path: path.parent().unwrap_or(Path::new(".")).to_path_buf(),
            })),
            Err(_) => {
                match Self::holder(berth) {
                    Some(pid) => say!("ark: this berth's enclosure lock is held by pid {pid}"),
                    None => say!(
                        "ark: this berth's enclosure lock is held by another process (/proc/locks does not name it)"
                    ),
                }
                Ok(None)
            }
        }
    }

    /// The pid holding `berth`'s lock, where `/proc/locks` gives it; for what ark prints only.
    pub fn holder(berth: &Berth) -> Option<u32> {
        let meta = fs::symlink_metadata(Self::path(berth)).ok()?;
        // /proc/locks names a file as `<major>:<minor>:<inode>`, the device numbers in hex.
        let wanted = format!(
            "{:02x}:{:02x}:{}",
            libc::major(meta.dev()),
            libc::minor(meta.dev()),
            meta.ino()
        );
        let text = fs::read_to_string("/proc/locks").ok()?;
        text.lines()
            .filter(|line| !line.contains("->"))
            .find_map(|line| {
                // `<n>: FLOCK ADVISORY WRITE <pid> <major>:<minor>:<inode> <start> <end>`
                let fields: Vec<&str> = line.split_whitespace().collect();
                (fields.get(1) == Some(&"FLOCK") && fields.get(5) == Some(&wanted.as_str()))
                    .then(|| fields.get(4)?.parse().ok())
                    .flatten()
            })
    }

    /// Whether this lock is the one on `berth`'s lock file (same berth, same file on disk).
    fn proves(&self, berth: &Berth) -> bool {
        let held = self.flock.file().metadata();
        let on_disk = fs::metadata(Self::path(berth));
        self.data_root == berth.data_root
            && matches!(
                (held, on_disk),
                (Ok(held), Ok(on_disk)) if held.dev() == on_disk.dev() && held.ino() == on_disk.ino()
            )
    }
}

impl std::fmt::Debug for Enclosure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Enclosure")
            .field("prefix", &self.prefix)
            .field("enabled", &self.enabled)
            .field("not_delegated", &self.not_delegated)
            .field("stale_left", &self.stale_left)
            .field("stale_killed", &self.stale_killed)
            .field("stale_removed", &self.stale_removed)
            .finish_non_exhaustive()
    }
}

impl Enclosure {
    /// Sense this process's own cgroup from its limit chain and establish there, under this
    /// berth's lock. Without the lock nothing is touched and every child falls back.
    pub fn sense(chain: &LimitChain, berth: &Berth, lock: Option<BerthLock>) -> Self {
        let own = match (&chain.cgroup, chain.boundaries.first()) {
            // Only the level this process is in: the leaf-most boundary whose directory is the
            // process's own cgroup path (a process at the hierarchy root has no such boundary).
            (CgroupState::Unified { leaf: path, .. }, Some(level))
                if level.kind != BoundaryKind::VirtualMachine
                    && !path.trim_matches('/').is_empty()
                    && level.source.ends_with(path.trim_start_matches('/')) =>
            {
                Some(level.source.clone())
            }
            _ => None,
        };
        let at_root = matches!(
            &chain.cgroup,
            CgroupState::Unified { leaf, .. } if leaf.trim_matches('/').is_empty()
        );
        match (own, lock) {
            (Some(own), Some(lock)) => {
                Self::establish(Box::new(DirFs::at(own)), std::process::id(), berth, lock)
            }
            (Some(_), None) => Self::refused(
                Box::new(DirFs::at(PathBuf::new())),
                berth,
                NoLeaf::NoBerthLock,
            ),
            (None, _) => Self::refused(
                Box::new(DirFs::at(PathBuf::new())),
                berth,
                if at_root {
                    NoLeaf::AtNamespaceRoot
                } else {
                    NoLeaf::NoCgroupV2
                },
            ),
        }
    }

    fn refused(fs: Box<dyn CgroupFs>, berth: &Berth, why: NoLeaf) -> Self {
        Self {
            fs: Arc::from(fs),
            prefix: leaf_prefix(berth),
            nonce: run_nonce(),
            supervisor: None,
            enabled: BTreeSet::new(),
            ours: BTreeSet::new(),
            not_delegated: Some(why),
            pid: std::process::id(),
            own: None,
            stale_left: 0,
            stale_killed: 0,
            stale_removed: 0,
            unlisted_left: 0,
            ledger_dropped: 0,
            ledger: None,
            unledgered: std::sync::Mutex::new(Vec::new()),
            // SAFETY: geteuid has no preconditions.
            owner_uid: unsafe { libc::geteuid() },
            _lock: None,
        }
    }

    /// Establish in the cgroup `fs` is rooted at, as process `pid`, holding `lock` (this berth's
    /// exclusive lock) for the enclosure's life: check the cgroup is dedicated and delegated,
    /// move `pid` into its own leaf, enable controllers, and kill and remove the leaves a dead
    /// ark of this berth left. A lock that is not this berth's touches nothing
    /// ([`NoLeaf::NoBerthLock`]); any other check that fails touches nothing and records why.
    pub fn establish(fs: Box<dyn CgroupFs>, pid: u32, berth: &Berth, lock: BerthLock) -> Self {
        // SAFETY: geteuid has no preconditions.
        Self::establish_as(fs, pid, berth, lock, unsafe { libc::geteuid() })
    }

    /// [`Enclosure::establish`], with the uid an old scope and its leaves must be owned by
    /// before ark touches them (`geteuid` outside tests).
    fn establish_as(
        fs: Box<dyn CgroupFs>,
        pid: u32,
        berth: &Berth,
        lock: BerthLock,
        owner_uid: u32,
    ) -> Self {
        let proven = lock.proves(berth);
        let mut enclosure = Self {
            fs: Arc::from(fs),
            prefix: leaf_prefix(berth),
            nonce: run_nonce(),
            supervisor: None,
            enabled: BTreeSet::new(),
            ours: BTreeSet::new(),
            not_delegated: None,
            pid,
            own: None,
            stale_left: 0,
            stale_killed: 0,
            stale_removed: 0,
            unlisted_left: 0,
            ledger_dropped: 0,
            unledgered: std::sync::Mutex::new(Vec::new()),
            // The ledger lives in the directory the lock was taken in, held open: never resolved
            // by its path again.
            ledger: if proven {
                match Ledger::held(&lock) {
                    Ok(ledger) => Some(ledger),
                    Err(error) => {
                        say(&format!(
                            "ark: the berth's enclosure directory could not be held for its leaf \
                             ledger ({error}); no leaf is ledgered and none in an old scope is \
                             touched"
                        ));
                        None
                    }
                }
            } else {
                None
            },
            owner_uid,
            _lock: Some(lock),
        };
        if !proven {
            enclosure.not_delegated = Some(NoLeaf::NoBerthLock);
            return enclosure;
        }
        if let Err(why) = enclosure.try_establish() {
            enclosure.not_delegated = Some(why);
        }
        enclosure
    }

    fn try_establish(&mut self) -> Result<(), NoLeaf> {
        let here = Path::new("");
        // 1. Dedicated: this process alone.
        let procs = self
            .fs
            .read(Path::new("cgroup.procs"))
            .map_err(|_| NoLeaf::NotWritable)?;
        let others = procs
            .split_whitespace()
            .filter(|pid| pid.parse::<u32>().ok() != Some(self.pid))
            .count();
        if others > 0 {
            return Err(NoLeaf::Shared);
        }
        // 2. No child cgroup ark did not make for this berth.
        let children = self.fs.child_dirs(here).map_err(|_| NoLeaf::NotWritable)?;
        let foreign = children
            .iter()
            .filter(|name| !name.starts_with(&self.prefix))
            .count();
        if foreign > 0 {
            return Err(NoLeaf::ForeignChildren);
        }
        // A supervisor leaf of this berth that holds anyone but this process is not ours: the
        // lock rules out a live ark of this berth, so something else lives there.
        let supervisor = format!("{}supervisor", self.prefix);
        if children.contains(&supervisor) {
            let inside = self
                .fs
                .read(&Path::new(&supervisor).join("cgroup.procs"))
                .map_err(|_| NoLeaf::NotWritable)?;
            if inside
                .split_whitespace()
                .any(|pid| pid.parse::<u32>().ok() != Some(self.pid))
            {
                return Err(NoLeaf::Shared);
            }
        }
        // 3. A domain cgroup (the root has no cgroup.type and is a domain).
        if let Ok(kind) = self.fs.read(Path::new("cgroup.type")) {
            if kind.trim() != "domain" {
                return Err(NoLeaf::NotDomain);
            }
        }
        // 4. Delegated to this process.
        if !(self.fs.writable(here)
            && self.fs.writable(Path::new("cgroup.procs"))
            && self.fs.writable(Path::new("cgroup.subtree_control")))
        {
            return Err(NoLeaf::NotWritable);
        }
        // Move ark into its own leaf first: the no-internal-process rule.
        let leaf = Path::new(&supervisor);
        let made = !children.contains(&supervisor);
        if made {
            self.ledger_before_mkdir(&supervisor);
            self.fs.mkdir(leaf).map_err(|_| NoLeaf::SelfMoveFailed)?;
        }
        let wrote = self
            .fs
            .write(&leaf.join("cgroup.procs"), &self.pid.to_string())
            .is_ok();
        // Where ark now is, from its own `/proc/<pid>/cgroup`: the authority when the leaf's
        // `cgroup.procs` cannot be read back after a write that took.
        let landed = || {
            self.fs
                .membership(self.pid)
                .and_then(|now| own_path_from(&now, &supervisor))
                .is_some()
        };
        let moved = wrote
            && match self.fs.read(&leaf.join("cgroup.procs")) {
                Ok(text) => text.split_whitespace().any(|p| p == self.pid.to_string()),
                Err(_) => landed(),
            };
        if !moved {
            // A leaf this attempt made and could not move into is removed, not left behind.
            if made {
                let _ = self.fs.rmdir(leaf);
            }
            return Err(NoLeaf::SelfMoveFailed);
        }
        self.supervisor = Some(supervisor.clone());
        self.own = self
            .fs
            .membership(self.pid)
            .and_then(|now| own_path_from(&now, &supervisor));
        // Enable what the parent offers us, remembering what was on already: release turns off
        // only the difference, never a controller that was on when ark arrived.
        // `None` when it cannot be read: ark then does not know what it turned on, and release
        // turns nothing off rather than guess (a guess could be a controller the parent owns).
        let before = self
            .fs
            .read(Path::new("cgroup.subtree_control"))
            .ok()
            .map(|text| controller_set(&text));
        if before.is_none() {
            say!(
                "ark: cgroup.subtree_control could not be read before enabling: ark does not know \
                 which controllers it turns on, and will turn none off at release"
            );
        }
        let offered: BTreeSet<String> = self
            .fs
            .read(Path::new("cgroup.controllers"))
            .map(|text| text.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default();
        let wanted: Vec<&str> = CONTROLLERS
            .iter()
            .copied()
            .filter(|controller| offered.contains(*controller))
            .collect();
        if !wanted.is_empty() {
            let line = wanted
                .iter()
                .map(|controller| format!("+{controller}"))
                .collect::<Vec<_>>()
                .join(" ");
            if self
                .fs
                .write(Path::new("cgroup.subtree_control"), &line)
                .is_err()
            {
                // A partial enable may have taken: release disables exactly what it added.
                self.enabled = self.listed_controllers();
                self.ours = turned_on(&self.enabled, before.as_ref());
                return Err(NoLeaf::EnableFailed);
            }
        }
        self.enabled = self
            .fs
            .read(Path::new("cgroup.subtree_control"))
            .map(|text| {
                text.split_whitespace()
                    .map(|word| word.trim_start_matches('+').to_string())
                    .collect()
            })
            .map_err(|_| NoLeaf::EnableFailed)?;
        self.ours = turned_on(&self.enabled, before.as_ref());
        // Leaves a dead ark of this berth left (the lock proves it is dead): kill what still runs
        // in them, remove them, and count both.
        for name in children {
            if name == supervisor {
                continue;
            }
            let leaf = Path::new(&name);
            if populated(&*self.fs, leaf) != Some(0)
                && self.fs.write(&leaf.join("cgroup.kill"), "1").is_ok()
            {
                self.stale_killed += 1;
            }
            if remove_leaf(&*self.fs, &name) != LeafEnd::Left {
                self.stale_removed += 1;
            } else {
                self.stale_left += 1;
            }
        }
        if self.stale_removed + self.stale_left > 0 {
            say!(
                "ark: a previous ark of this berth left {} leaf(s): {} killed, {} removed, {} kept",
                self.stale_removed + self.stale_left,
                self.stale_killed,
                self.stale_removed,
                self.stale_left
            );
        }
        self.clear_old_scopes();
        Ok(())
    }

    /// Write a leaf into the berth's ledger before it is made (write-ahead): a leaf ark made is
    /// a leaf the ledger lists, so a later ark of this berth started in another cgroup can prove
    /// it is this berth's. A filesystem that cannot say where it is ledgers nothing. A ledger that
    /// cannot be written never refuses the leaf: the leaf is still made and bound, and it is kept
    /// as not recorded. One line on each change: when recording first fails (naming the leaf),
    /// and when an append works again, which then records every leaf this incarnation could not
    /// and says how many.
    fn ledger_before_mkdir(&self, name: &str) {
        let (Some(ledger), Some(root)) = (&self.ledger, self.fs.root()) else {
            return;
        };
        let leaf = root.join(name);
        let mut unledgered = self
            .unledgered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match ledger.append(&leaf) {
            Err(error) => {
                if unledgered.is_empty() {
                    say(&format!(
                        "ark: the berth's leaf ledger could not be written ({error}); {} is made \
                         and bound but not recorded. If this ark dies, a later ark started in this \
                         same cgroup clears it as usual; one started in another cgroup cannot prove \
                         it this berth's, and reports and leaves it",
                        leaf.display()
                    ));
                }
                unledgered.push(leaf);
            }
            Ok(()) if !unledgered.is_empty() => {
                let count = unledgered.len();
                let mut recorded = 0_usize;
                for missed in unledgered.iter() {
                    if let Err(error) = ledger.append(missed) {
                        // Written once already in this call: a failure now is a new change, said
                        // with what is still not recorded.
                        say(&format!(
                            "ark: the berth's leaf ledger could not be written ({error}) while \
                             recording the leaves it had missed; {} of {count} remain not \
                             recorded",
                            count - recorded
                        ));
                        break;
                    }
                    recorded += 1;
                }
                // Keep the failed entry and every entry we have yet to try.
                unledgered.drain(..recorded);
                if recorded == count {
                    say(&format!(
                        "ark: the berth's leaf ledger can be written again; the {count} leaf(s) \
                         this ark could not record are now recorded"
                    ));
                }
            }
            Ok(()) => {}
        }
    }

    /// Leaves a dead ark of this berth made in another scope (an earlier incarnation run in a
    /// different cgroup) and left behind. Under the berth's lock (which proves that ark dead),
    /// a leaf there is killed and removed only when every proof holds together:
    ///
    /// - the lock, and the enclosure directory's path still naming the directory the lock was
    ///   taken in (otherwise nothing is cleared, with one line);
    /// - the berth's private ledger lists it, as an absolute path with no `..` under the cgroup
    ///   mount ark itself is in (any other line is dropped and counted);
    /// - its scope is another directory than ark's current one, by device and inode, never by
    ///   string; that scope is on a cgroup2 filesystem; and the scope and the leaf are
    ///   directories (never followed through a symlink) owned by this user;
    /// - the leaf is not ark's own cgroup or an ancestor of it (by device and inode), and ark's
    ///   own pid is not in its subtree.
    ///
    /// A leaf with this berth's prefix that the ledger does not list is reported and left. The
    /// old scope itself is never written.
    fn clear_old_scopes(&mut self) {
        let (Some(ledger), Some(root)) = (&self.ledger, self.fs.root()) else {
            return;
        };
        if ledger.replaced() {
            say(
                "ark: the berth's enclosure directory was replaced under this ark; no leaf in an \
                 old scope is touched, and old leaves are left",
            );
            return;
        }
        let Some(mount) = self.fs.mount() else {
            say(
                "ark: the cgroup2 mount ark is in is not known; no leaf in an old scope is touched",
            );
            return;
        };
        let Some(current_scope) = dev_ino(&root) else {
            say("ark: ark's own cgroup cannot be read; no leaf in an old scope is touched");
            return;
        };
        let entries = match ledger.read() {
            Ok(entries) => entries,
            Err(error) => {
                say(&format!(
                    "ark: the berth's leaf ledger could not be read ({error}); no leaf in an old \
                     scope is touched"
                ));
                return;
            }
        };
        // Ark's own cgroup and every ancestor of it, by device and inode: never killed or removed.
        let protected: BTreeSet<(u64, u64)> = self
            .supervisor
            .as_ref()
            .map(|supervisor| root.join(supervisor))
            .iter()
            .flat_map(|own| own.ancestors().map(Path::to_path_buf).collect::<Vec<_>>())
            .filter_map(|path| dev_ino(&path))
            .collect();
        let mut kept = Vec::new();
        let mut dropped = 0_u32;
        let mut scopes: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        for entry in entries {
            let well_formed = entry.is_absolute()
                && !entry
                    .components()
                    .any(|part| part == std::path::Component::ParentDir)
                && entry.starts_with(&mount);
            let parts = (
                entry.parent(),
                entry.file_name().and_then(|name| name.to_str()),
            );
            let (true, (Some(scope), Some(name))) = (well_formed, parts) else {
                dropped += 1;
                continue;
            };
            // Never this berth's: an entry the ledger cannot vouch for is dropped.
            if !name.starts_with(&self.prefix) {
                dropped += 1;
                continue;
            }
            if dev_ino(scope) == Some(current_scope) {
                // The current scope's leaves were judged above; one not found is dropped, and any
                // other (still there, or its stat failed otherwise) stays listed.
                if !not_found(&entry) {
                    kept.push(entry);
                }
                continue;
            }
            scopes
                .entry(scope.to_path_buf())
                .or_default()
                .insert(name.to_string());
        }
        if dropped > 0 {
            say(&format!(
                "ark: {dropped} line(s) of the berth's leaf ledger were dropped: not an absolute \
                 path under the cgroup mount ark is in without `..`, or not a leaf of this berth"
            ));
        }
        self.ledger_dropped += dropped;
        let (mut killed, mut removed, mut left) = (0_u32, 0_u32, 0_u32);
        for (scope, listed) in scopes {
            let keep_all = |kept: &mut Vec<PathBuf>| {
                kept.extend(listed.iter().map(|name| scope.join(name)));
            };
            match fs::symlink_metadata(&scope) {
                // The scope is gone, and every leaf in it with it.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Ok(meta) if meta.file_type().is_dir() && meta.uid() == self.owner_uid => {}
                _ => {
                    say(
                        "ark: an old scope of this berth's leaves is not a directory owned by \
                         this user; nothing in it is touched",
                    );
                    left += u32::try_from(listed.len()).unwrap_or(u32::MAX);
                    keep_all(&mut kept);
                    continue;
                }
            }
            if !self.fs.on_cgroup2(&scope) {
                say(
                    "ark: an old scope of this berth's leaves is not on a cgroup2 filesystem; \
                     nothing in it is touched",
                );
                left += u32::try_from(listed.len()).unwrap_or(u32::MAX);
                keep_all(&mut kept);
                continue;
            }
            let Some(old) = self.fs.open_at(&scope) else {
                keep_all(&mut kept);
                continue;
            };
            let Ok(mut present) = old.child_dirs(Path::new("")) else {
                left += u32::try_from(listed.len()).unwrap_or(u32::MAX);
                keep_all(&mut kept);
                continue;
            };
            // The supervisor leaf last: the children's leaves are emptied first.
            let supervisor = format!("{}supervisor", self.prefix);
            present.sort_by_key(|name| *name == supervisor);
            for name in present {
                if !name.starts_with(&self.prefix) {
                    continue;
                }
                if !listed.contains(&name) {
                    say(&format!(
                        "ark: {name} in an old scope carries this berth's prefix but its ledger \
                         does not list it; it is left"
                    ));
                    self.unlisted_left += 1;
                    continue;
                }
                let at = scope.join(&name);
                let owned = fs::symlink_metadata(&at)
                    .is_ok_and(|meta| meta.file_type().is_dir() && meta.uid() == self.owner_uid);
                if !owned {
                    say(&format!(
                        "ark: {name} in an old scope is not a directory owned by this user; it \
                         is left"
                    ));
                    left += 1;
                    kept.push(at);
                    continue;
                }
                let leaf = Path::new(&name);
                let is_ark = dev_ino(&at).is_none_or(|id| protected.contains(&id))
                    || holds_pid(&*old, leaf, self.pid) != Some(false);
                if is_ark {
                    say(&format!(
                        "ark: {name} in an old scope is ark's own cgroup, an ancestor of it, or \
                         holds ark itself (or cannot be read); it is left"
                    ));
                    left += 1;
                    kept.push(at);
                    continue;
                }
                if populated(&*old, leaf) != Some(0)
                    && old.write(&leaf.join("cgroup.kill"), "1").is_ok()
                {
                    killed += 1;
                }
                if remove_leaf(&*old, &name) != LeafEnd::Left {
                    removed += 1;
                } else {
                    left += 1;
                    kept.push(at);
                }
            }
        }
        if let Err(error) = ledger.rewrite(&kept) {
            say(&format!(
                "ark: the berth's leaf ledger could not be rewritten ({error})"
            ));
        }
        self.stale_killed += killed;
        self.stale_removed += removed;
        self.stale_left += left;
        if killed + removed + left > 0 {
            say(&format!(
                "ark: a dead ark of this berth left {} leaf(s) in an old scope: {killed} killed, \
                 {removed} removed, {left} kept",
                removed + left
            ));
        }
    }

    /// The controllers `cgroup.subtree_control` lists now; empty when unreadable.
    fn listed_controllers(&self) -> BTreeSet<String> {
        self.fs
            .read(Path::new("cgroup.subtree_control"))
            .map(|text| {
                text.split_whitespace()
                    .map(|word| word.trim_start_matches('+').to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Why no leaf can be made, or `None` when the enclosure is established.
    pub fn not_delegated(&self) -> Option<NoLeaf> {
        self.not_delegated
    }

    /// The controllers enabled for ark's leaves.
    pub fn enabled(&self) -> &BTreeSet<String> {
        &self.enabled
    }

    /// Whether this established enclosure bounds memory on a kernel with no `memory.peak` (before
    /// 5.19), read from ark's own supervisor leaf: memory quota kills are then judged from the
    /// counters alone. `false` when not established or memory is not enabled.
    pub fn lacks_memory_peak(&self) -> bool {
        match (&self.supervisor, &self.not_delegated) {
            (Some(supervisor), None) if self.enabled.contains("memory") => self
                .fs
                .read(&Path::new(supervisor).join("memory.peak"))
                .is_err(),
            _ => false,
        }
    }

    /// Leaves of a previous ark of this berth that could not be removed and were kept.
    pub fn stale_left(&self) -> u32 {
        self.stale_left
    }

    /// Leaves of a previous ark of this berth whose processes were killed at establishment.
    pub fn stale_killed(&self) -> u32 {
        self.stale_killed
    }

    /// Leaves of a previous ark of this berth removed at establishment.
    pub fn stale_removed(&self) -> u32 {
        self.stale_removed
    }

    /// Undo [`Enclosure::establish`]: disable the controllers it turned on, move ark back into
    /// `<own>` and remove its supervisor leaf. While any leaf of this berth still holds a process
    /// nothing is disabled or moved, and the error says how many leaves are populated.
    pub fn release(&mut self) -> Result<(), String> {
        let Some(supervisor) = self.supervisor.clone() else {
            return Ok(());
        };
        let leaves: Vec<String> = self
            .fs
            .child_dirs(Path::new(""))
            .unwrap_or_default()
            .into_iter()
            .filter(|name| name.starts_with(&self.prefix) && *name != supervisor)
            .collect();
        let busy = leaves
            .iter()
            .filter(|name| populated(&*self.fs, Path::new(name.as_str())) != Some(0))
            .count();
        if busy > 0 {
            return Err(format!(
                "{busy} leaf(s) of this berth still hold processes: controllers left enabled"
            ));
        }
        for name in &leaves {
            let _ = remove_tree(&*self.fs, Path::new(name.as_str()));
        }
        self.supervisor = None;
        if !self.ours.is_empty() {
            let line = self
                .ours
                .iter()
                .map(|controller| format!("-{controller}"))
                .collect::<Vec<_>>()
                .join(" ");
            self.fs
                .write(Path::new("cgroup.subtree_control"), &line)
                .map_err(|error| format!("disabling controllers: {error}"))?;
            self.ours.clear();
            self.enabled.clear();
        }
        self.fs
            .write(Path::new("cgroup.procs"), &self.pid.to_string())
            .map_err(|error| format!("moving ark back: {error}"))?;
        self.fs
            .rmdir(Path::new(&supervisor))
            .map_err(|error| format!("removing the supervisor leaf: {error}"))
    }
}

impl Drop for Enclosure {
    fn drop(&mut self) {
        if let Err(why) = self.release() {
            say!("ark: could not release ark's own cgroup: {why}");
        }
    }
}

/// Refuse a file or directory not owned by `uid`.
fn refuse_unless_owned(meta: &fs::Metadata, uid: u32) -> io::Result<()> {
    if meta.uid() == uid {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the berth's lock is not owned by this user",
        ))
    }
}

/// A path's device and inode, the path's last component not followed; `None` when unreadable.
fn dev_ino(path: &Path) -> Option<(u64, u64)> {
    fs::symlink_metadata(path)
        .ok()
        .map(|meta| (meta.dev(), meta.ino()))
}

/// Whether `pid` is in the leaf or any cgroup below it: `None` when a `cgroup.procs` of the
/// subtree, or its list of child cgroups, cannot be read.
fn holds_pid(fs: &dyn CgroupFs, leaf: &Path, pid: u32) -> Option<bool> {
    let procs = fs.read(&leaf.join("cgroup.procs")).ok()?;
    if procs
        .split_whitespace()
        .any(|seen| seen.parse::<u32>().ok() == Some(pid))
    {
        return Some(true);
    }
    for child in fs.child_dirs(leaf).ok()? {
        if holds_pid(fs, &leaf.join(child), pid)? {
            return Some(true);
        }
    }
    Some(false)
}

/// The cgroup2 filesystem's magic number (`CGROUP2_SUPER_MAGIC`).
const CGROUP2_MAGIC: i64 = 0x6367_7270;

/// Whether `abs` is on a cgroup2 filesystem (`statfs`); `false` when it cannot be told.
fn is_cgroup2(abs: &Path) -> bool {
    let Ok(c_path) = std::ffi::CString::new(abs.as_os_str().as_encoded_bytes()) else {
        return false;
    };
    // SAFETY: an all-zero `statfs` is a valid value of a plain C struct.
    let mut buf: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c_path` is NUL-terminated and outlives the call; `buf` is a valid, writable
    // `statfs`.
    if unsafe { libc::statfs(c_path.as_ptr(), &mut buf) } != 0 {
        return false;
    }
    // `f_type` is an i64 on some targets and a narrower integer on others: compare widened.
    i128::from(buf.f_type) == i128::from(CGROUP2_MAGIC)
}

/// The cgroup2 mount point `path` is under, from `/proc/self/mountinfo` (the deepest one);
/// `None` when none is.
fn cgroup2_mount_of(path: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string("/proc/self/mountinfo").ok()?;
    text.lines()
        .filter_map(|line| {
            let (mount, kind) = line.split_once(" - ")?;
            (kind.split_whitespace().next()? == "cgroup2")
                .then(|| mount.split_whitespace().nth(4).map(PathBuf::from))
                .flatten()
        })
        .filter(|mount| path.starts_with(mount))
        .max_by_key(|mount| mount.components().count())
}

/// Whether a leaf is populated: `Some(0)` empty, `None` unreadable.
fn populated(fs: &dyn CgroupFs, leaf: &Path) -> Option<u64> {
    fs.read(&leaf.join("cgroup.events"))
        .ok()
        .and_then(|text| event_count(&text, "populated"))
}

/// Remove a leaf and every cgroup below it, waiting up to [`LEAF_DRAIN`] for the subtree to
/// empty. Removal is depth-first, so an empty sub-cgroup a child made never keeps the leaf.
/// Holds no lock: callers pass the filesystem handle, never the enclosure guard.
fn remove_leaf(fs: &dyn CgroupFs, leaf: &str) -> LeafEnd {
    let deadline = Instant::now() + LEAF_DRAIN;
    let path = Path::new(leaf);
    let mut retry_empty = false;
    loop {
        match remove_tree(fs, path) {
            Ok(()) => return LeafEnd::Emptied,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return LeafEnd::Gone,
            Err(_) if retry_empty || Instant::now() >= deadline => return LeafEnd::Left,
            Err(_) => {}
        }
        retry_empty = populated(fs, path) == Some(0);
        if !retry_empty {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Remove descendants first. Only the root removal establishes the leaf's fate.
fn remove_tree(fs: &dyn CgroupFs, rel: &Path) -> io::Result<()> {
    for child in fs.child_dirs(rel).unwrap_or_default() {
        let _ = remove_tree(fs, &rel.join(child));
    }
    fs.rmdir(rel)
}

/// How many processes a leaf and every cgroup below it hold now (0 where unreadable).
fn subtree_procs(fs: &dyn CgroupFs, leaf: &Path) -> u64 {
    let own = fs
        .read(&leaf.join("cgroup.procs"))
        .map(|text| text.split_whitespace().count() as u64)
        .unwrap_or(0);
    let below: u64 = fs
        .child_dirs(leaf)
        .unwrap_or_default()
        .into_iter()
        .map(|child| subtree_procs(fs, &leaf.join(child)))
        .sum();
    own + below
}

/// Twelve hex digits from the kernel's random source, distinct per run, so two runs of one
/// berth never share a child leaf name. A clock-and-pid digest stands in if it is unreadable.
fn run_nonce() -> String {
    let mut bytes = [0u8; 6];
    let read = fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    if read.is_err() {
        let seed = format!(
            "{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        );
        bytes.copy_from_slice(&Sha256::digest(seed.as_bytes())[..6]);
    }
    hex::encode(bytes)
}

/// `ark-<first 12 hex of sha256(data root)>-`: this berth's leaf names begin with it.
fn leaf_prefix(berth: &Berth) -> String {
    let digest = Sha256::digest(berth.data_root.as_os_str().as_encoded_bytes());
    format!("ark-{}-", &hex::encode(digest)[..12])
}

/// A child name as a cgroup name component.
fn leaf_component(name: &str) -> String {
    name.chars()
        .take(48)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// What making a child's leaf achieved.
struct LeafApplied {
    /// The leaf, when one was made.
    leaf: Option<String>,
    /// Per resource, why the leaf does not hold it.
    refused: BTreeMap<BoundResource, NoLeaf>,
    /// Per resource, the knobs that held without a write.
    notes: BTreeMap<BoundResource, Vec<KnobNote>>,
    /// Whether `memory.max` itself was written and read back, whatever the other memory knobs did.
    memory_max_held: bool,
    /// The writes that were made and read back.
    held: Vec<KnobWrite>,
}

/// What the driver holds for one running bounded child.
struct LeafRecord {
    name: String,
    leaf: Option<String>,
    before: LeafEvents,
    memory_limit: Option<u64>,
    tier: EffectiveTier,
    /// ark itself sent the child a SIGKILL (or killed its leaf): such a death is never the bound's.
    ark_killed: bool,
    /// The knob writes that held at start, re-read at settle for drift.
    held: Vec<KnobWrite>,
    /// The child was last seen (at a stats read, a signal or a recheck) outside its leaf.
    left_leaf: bool,
    /// What the child holds now: as it started, or lower after a recheck. Never raised.
    enforcement: Enforcement,
    /// Every drift a recheck saw while the child ran, named again at settle.
    seen: Vec<Drift>,
    /// Per knob, how many times a recheck put it back.
    reapplied: Vec<(CgroupKnob, u32)>,
    /// Per knob, how many consecutive looks have put it back: a look that finds it as written
    /// ends the run, and a run of [`ark_core::drift::CONTESTED_TICKS`] lowers its resource.
    contested: Vec<(CgroupKnob, u32)>,
    /// How many looks could not read the leaf for a reason other than "not found": nothing was
    /// judged from them.
    unknown_looks: u32,
    /// The tier the child's quota requires, if any: a lowering's one reason is the loss that
    /// took the tier below it ([`deciding_cause`]).
    required: Option<EffectiveTier>,
    /// BD8: the processes ark read from the leaf before it killed the leaf, reaped by their own
    /// pids at settle ([`reap_killed`]).
    killed: Vec<KilledPid>,
}

/// BD8: a process read from a leaf before ark killed it, by its pid and its start time (so a
/// reused pid is never taken for it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KilledPid {
    pid: libc::pid_t,
    start: u64,
}

/// A process's state letter, parent pid and start time from `/proc/<pid>/stat`.
fn proc_stat(pid: libc::pid_t) -> Option<(char, libc::pid_t, u64)> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name may hold spaces and parentheses: the fields start after the last ") ".
    let mut fields = text.rsplit_once(") ")?.1.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let ppid = fields.next()?.parse().ok()?;
    // Field 22 of the line is the start time; `fields` began at field 3 and has given two.
    let start = fields.nth(17)?.parse().ok()?;
    Some((state, ppid, start))
}

/// Every pid listed in a leaf and the cgroups below it, except `except` (the supervised child,
/// which its own reaper waits on), each with its start time; a pid whose `/proc` cannot be read
/// is gone already and is left out.
fn read_before_kill(fs: &dyn CgroupFs, leaf: &Path, except: u32) -> Vec<KilledPid> {
    let mut out = Vec::new();
    let mut pending = vec![leaf.to_path_buf()];
    while let Some(dir) = pending.pop() {
        if let Ok(text) = fs.read(&dir.join("cgroup.procs")) {
            for pid in text
                .split_whitespace()
                .filter_map(|p| p.parse::<u32>().ok())
            {
                if pid == except {
                    continue;
                }
                let Ok(pid) = libc::pid_t::try_from(pid) else {
                    continue;
                };
                if let Some((_, _, start)) = proc_stat(pid) {
                    out.push(KilledPid { pid, start });
                }
            }
        }
        for child in fs.child_dirs(&dir).unwrap_or_default() {
            pending.push(dir.join(child));
        }
    }
    out
}

/// BD8: reaps, by its own pid and never by a wait for any child, each process read from a
/// killed leaf that is now this process's child (a subreaper adopts an orphan of the leaf).
/// A pid that is not this process's child, or whose start time differs (the pid was reused),
/// is skipped without a line; one still alive when `bound` runs out is named in one line and
/// left. `supervised` are the pids their own reapers wait on, never touched here.
fn reap_killed(name: &str, killed: &[KilledPid], supervised: &[u32], bound: Duration) {
    // SAFETY: getpid takes nothing and cannot fail.
    let me = unsafe { libc::getpid() };
    let deadline = Instant::now() + bound;
    let mut waiting: Vec<KilledPid> = killed
        .iter()
        .copied()
        .filter(|k| {
            !supervised
                .iter()
                .any(|&s| libc::pid_t::try_from(s) == Ok(k.pid))
        })
        .collect();
    loop {
        waiting.retain(|k| {
            let Some((_, ppid, start)) = proc_stat(k.pid) else {
                // Gone: reaped already, by this process or by another parent.
                return false;
            };
            if ppid != me || start != k.start {
                // Not this process's child (yet, or at all), or not the process read: skipped.
                return ppid != me && start == k.start && Instant::now() < deadline;
            }
            let mut status = 0;
            // SAFETY: a wait for this one pid, which is this process's child with the start time
            // read from the leaf; WNOHANG never blocks.
            let reaped = unsafe { libc::waitpid(k.pid, &mut status, libc::WNOHANG) };
            reaped != k.pid
        });
        if waiting.is_empty() || Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    for k in waiting {
        // Only a process that is still this process's child is named: one that never became it
        // is not ark's to report.
        if proc_stat(k.pid).is_some_and(|(_, ppid, start)| ppid == me && start == k.start) {
            say(&format!(
                "ark: pid {} from the leaf of {name} was not dead {}s after the leaf was killed; \
                 it is left, unreaped",
                k.pid,
                bound.as_secs()
            ));
        }
    }
}

/// Starts children like [`NativeDriver`] and bounds those that declare a bound.
pub struct BoundingDriver {
    native: NativeDriver,
    enclosure: Mutex<Enclosure>,
    envelope: Option<RuntimeEnvelope>,
    chain: LimitChain,
    page_bytes: u64,
    swap_total: Option<u64>,
    seq: AtomicU64,
    running: Mutex<HashMap<u32, LeafRecord>>,
}

impl std::fmt::Debug for BoundingDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoundingDriver").finish_non_exhaustive()
    }
}

impl BoundingDriver {
    /// Sense the limit chain, establish in ark's own cgroup, and bound children by the
    /// manifest's envelope and each child's quota.
    pub fn sense(
        berth: &Berth,
        envelope: Option<RuntimeEnvelope>,
        lock: Option<BerthLock>,
    ) -> Self {
        let chain = elohim_device_runtime::limits::sense();
        let enclosure = Enclosure::sense(&chain, berth, lock);
        match enclosure.not_delegated() {
            None => {
                say!(
                    "ark: children are bounded in leaves of ark's own cgroup ({})",
                    enclosure
                        .enabled()
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                if enclosure.lacks_memory_peak() {
                    say!(
                        "ark: this kernel has no memory.peak: memory quota kills are judged from the counters alone"
                    );
                }
            }
            Some(why) => {
                say!("ark: no leaf for children ({why:?}); a bound falls back to rlimit and nice")
            }
        }
        Self::with(enclosure, envelope, chain)
    }

    /// A driver over an established (or refused) enclosure and a sensed chain.
    pub fn with(
        enclosure: Enclosure,
        envelope: Option<RuntimeEnvelope>,
        chain: LimitChain,
    ) -> Self {
        // SAFETY: sysconf has no preconditions; it only reads a configuration value.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        Self {
            native: NativeDriver,
            enclosure: Mutex::new(enclosure),
            envelope,
            chain,
            page_bytes: u64::try_from(page).ok().filter(|p| *p > 0).unwrap_or(4096),
            swap_total: swap_total_bytes(),
            seq: AtomicU64::new(0),
            running: Mutex::new(HashMap::new()),
        }
    }

    /// Replace the machine's swap total this driver observed (`None` is unknown). A test seam for
    /// the absent-`memory.swap.max` rule; [`BoundingDriver::with`] reads `/proc/meminfo`.
    #[must_use]
    pub fn with_swap_total(mut self, swap_total: Option<u64>) -> Self {
        self.swap_total = swap_total;
        self
    }

    /// Why no leaf can be made, or `None` when ark's own cgroup is established.
    pub fn not_delegated(&self) -> Option<NoLeaf> {
        lock(&self.enclosure).not_delegated()
    }

    /// Make the child's leaf and apply what it can: the leaf, per resource why the leaf did not
    /// hold it, and per resource the knobs that held without a write.
    fn apply_leaf(
        &self,
        enclosure: &Enclosure,
        spec: &ChildSpec,
        bound: &ChildBound,
    ) -> LeafApplied {
        let mut refused = BTreeMap::new();
        let mut notes: BTreeMap<BoundResource, Vec<KnobNote>> = BTreeMap::new();
        // `start` refused an unexpressible figure before getting here.
        let plan = plan_writes(bound, self.page_bytes).unwrap_or_default();
        let name = format!(
            "{}{}-{}-{}",
            enclosure.prefix,
            enclosure.nonce,
            leaf_component(&spec.name),
            self.seq.fetch_add(1, Ordering::SeqCst)
        );
        enclosure.ledger_before_mkdir(&name);
        if let Err(why) = enclosure
            .fs
            .mkdir(Path::new(&name))
            .map_err(|_| NoLeaf::LeafCreateFailed)
        {
            for resource in bound.resources() {
                refused.insert(resource, why);
            }
            return LeafApplied {
                leaf: None,
                refused,
                notes,
                memory_max_held: false,
                held: Vec::new(),
            };
        }
        let mut memory_max_held = false;
        let mut held_writes = Vec::new();
        for write in &plan {
            let resource = write.knob.resource();
            // A refused memory knob does not stop `memory.max` being tried: the ceiling alone is
            // what a quota kill is witnessed against.
            if refused.contains_key(&resource) && write.knob != CgroupKnob::MemoryMax {
                continue;
            }
            if !enclosure.enabled.contains(write.knob.controller()) {
                refused.insert(resource, NoLeaf::ControllerMissing { resource });
                continue;
            }
            let file = Path::new(&name).join(write.knob.file());
            let held = match enclosure.fs.write(&file, &write.value) {
                Ok(()) => {
                    let matched = enclosure
                        .fs
                        .read(&file)
                        .is_ok_and(|read| read_back_matches(write, &read));
                    if matched {
                        held_writes.push(write.clone());
                    }
                    matched
                }
                // No swap controller file, on a machine with no swap: nothing can swap.
                Err(error)
                    if write.knob == CgroupKnob::MemorySwapMax
                        && swap_knob_satisfied(
                            error.kind() == io::ErrorKind::NotFound,
                            self.swap_total,
                        ) =>
                {
                    notes
                        .entry(resource)
                        .or_default()
                        .push(KnobNote::SwapKnobAbsentNoSwap);
                    true
                }
                Err(_) => false,
            };
            if write.knob == CgroupKnob::MemoryMax {
                memory_max_held = held;
            }
            if !held {
                refused
                    .entry(resource)
                    .or_insert(NoLeaf::KnobRefused { knob: write.knob });
            }
        }
        LeafApplied {
            leaf: Some(name),
            refused,
            notes,
            memory_max_held,
            held: held_writes,
        }
    }

    /// Note whether a running bounded child is still in its leaf, from `/proc/<pid>/cgroup`, at
    /// the moments ark already looks at it (a stats read, a signal). No periodic poll: the last
    /// such reading is what settle reports.
    fn note_membership(&self, pid: u32) {
        let (own, fs) = {
            let enclosure = lock(&self.enclosure);
            (enclosure.own.clone(), Arc::clone(&enclosure.fs))
        };
        let Some(own) = own else {
            return;
        };
        // Through the enclosure's filesystem (`/proc/<pid>/cgroup` on a real one), read without
        // holding the enclosure lock.
        let Some(now) = fs.membership(pid) else {
            return;
        };
        if let Some(record) = lock(&self.running).get_mut(&pid) {
            if let Some(leaf) = &record.leaf {
                record.left_leaf = !still_in(&now, &own, leaf);
            }
        }
    }

    /// How a leaf drifted from what was set at start: each held knob re-read, the leaf's
    /// existence, and the child's last known membership.
    fn drift(fs: &dyn CgroupFs, leaf: &str, held: &[KnobWrite], left_leaf: bool) -> Vec<Drift> {
        let mut out = Vec::new();
        match fs.read(&Path::new(leaf).join("cgroup.procs")) {
            Ok(_) => {}
            // Only "not found" means gone.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                out.push(Drift::LeafGone);
                return out;
            }
            // Unreadable for another reason: nothing more is judged at settle than what the
            // child's looks already saw.
            Err(_) => return out,
        }
        for write in held {
            let now = fs.read(&Path::new(leaf).join(write.knob.file()));
            if !now.is_ok_and(|now| read_back_matches(write, &now)) {
                out.push(Drift::KnobChanged { knob: write.knob });
            }
        }
        if left_leaf {
            out.push(Drift::LeftLeaf);
        }
        out
    }

    fn events(fs: &dyn CgroupFs, leaf: &str) -> LeafEvents {
        let read = |file: &str| fs.read(&Path::new(leaf).join(file)).ok();
        let memory = read("memory.events");
        let count = |key: &str| memory.as_deref().and_then(|text| event_count(text, key));
        LeafEvents {
            oom_kill: count("oom_kill"),
            oom_group_kill: count("oom_group_kill"),
            oom: count("oom"),
            high: count("high"),
            local_oom: read("memory.events.local")
                .as_deref()
                .and_then(|text| event_count(text, "oom")),
            pids_max: read("pids.events")
                .as_deref()
                .and_then(|text| event_count(text, "max")),
            peak: read("memory.peak").and_then(|text| text.trim().parse().ok()),
        }
    }
}

/// What the pre-exec hook does in the forked child. Plain integers only: the hook runs between
/// fork and exec, where only async-signal-safe calls are allowed and nothing may allocate.
#[derive(Clone, Copy)]
struct PreExec {
    join_fd: Option<i32>,
    parent: libc::pid_t,
    data_rlimit: Option<u64>,
    nice: Option<i32>,
}

impl PreExec {
    fn install(self, command: &mut std::process::Command) {
        let hook = move || -> io::Result<()> {
            if let Some(fd) = self.join_fd {
                // Moves this process into the leaf before the program runs.
                // SAFETY: The inherited descriptor takes one byte from a static slice.
                if unsafe { libc::write(fd, b"0".as_ptr().cast(), 1) } != 1 {
                    return Err(io::Error::last_os_error());
                }
            }
            // SAFETY: Zero selects this child and its own process group, with no pointers.
            if unsafe { libc::setpgid(0, 0) } != 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: PR_SET_PDEATHSIG takes a signal number and three unused zero arguments.
            if unsafe {
                libc::prctl(
                    libc::PR_SET_PDEATHSIG,
                    libc::SIGKILL as libc::c_ulong,
                    0,
                    0,
                    0,
                )
            } != 0
            {
                return Err(io::Error::last_os_error());
            }
            // The parent may have died before the death signal was armed.
            // SAFETY: getppid reads only the kernel parent id and takes no pointers.
            if unsafe { libc::getppid() } != self.parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            if let Some(bytes) = self.data_rlimit {
                let limit = libc::rlimit {
                    rlim_cur: bytes,
                    rlim_max: bytes,
                };
                // SAFETY: The initialized limit lives on the child stack for the entire call.
                if unsafe { libc::setrlimit(libc::RLIMIT_DATA, &limit) } != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            if let Some(nice) = self.nice {
                // SAFETY: The child sets its own priority using only copied integer arguments.
                if unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, nice) } != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        };
        // SAFETY: the hook above performs only async-signal-safe system calls on integers it
        // captured by copy, and never touches a lock, the allocator or shared state.
        unsafe {
            command.pre_exec(hook);
        }
    }
}

/// The nice the next child inherits: the calling thread's (nice is per thread on Linux, and a
/// forked child takes the forking thread's). `None` when it cannot be read: then no nice is
/// applied and nothing is said to hold the share.
fn inherited_nice() -> Option<i32> {
    nix::errno::Errno::clear();
    // SAFETY: getpriority takes plain integers and has no memory effects; errno was cleared just
    // above so a legitimate -1 is told apart from a failure.
    let nice = unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
    if nice == -1 && nix::errno::Errno::last_raw() != 0 {
        return None;
    }
    Some(nice)
}

/// `SwapTotal` from `/proc/meminfo`, in bytes; `None` when unreadable.
fn swap_total_bytes() -> Option<u64> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|line| line.starts_with("SwapTotal:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    kib.checked_mul(1024)
}

/// The controllers a `cgroup.subtree_control` text lists.
fn controller_set(text: &str) -> BTreeSet<String> {
    text.split_whitespace()
        .map(|word| word.trim_start_matches('+').to_string())
        .collect()
}

/// What ark turned on: listed now and not before. Nothing when what was on before is unknown.
fn turned_on(now: &BTreeSet<String>, before: Option<&BTreeSet<String>>) -> BTreeSet<String> {
    before.map_or_else(BTreeSet::new, |before| {
        now.difference(before).cloned().collect()
    })
}

/// Take a mutex, recovering the guard if a thread panicked while holding it: the maps it guards
/// are left consistent by every writer (each change is a single insert or remove).
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The data rlimit to apply for a declared memory ceiling: never above the current hard limit,
/// because an unprivileged process cannot raise it and the tighter limit already binds.
fn data_rlimit(bytes: u64) -> u64 {
    let mut current = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `current` is a valid, writable rlimit on this frame; getrlimit only writes it.
    if unsafe { libc::getrlimit(libc::RLIMIT_DATA, &mut current) } != 0 {
        return bytes;
    }
    bytes.min(current.rlim_max)
}

impl Driver for BoundingDriver {
    fn memory_pressure(&self) -> ark_core::shed::Pressure {
        self.native.memory_pressure()
    }

    fn fingerprint(&self) -> Fingerprint {
        let mut fingerprint = self.native.fingerprint();
        // The tier is per child, computed at each start and written to that child's passport
        // entry; the host as a whole advertises none.
        fingerprint.effective_tier = EffectiveTier::None;
        fingerprint.cgroup_v2_delegated = self.not_delegated().is_none();
        fingerprint
    }

    fn provides(&self) -> host_contract::Provides {
        self.native.provides()
    }

    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
        let bound = child_bound(self.envelope.as_ref(), spec.quota.as_ref());
        if !bound.declares_anything() {
            // Nothing to hold, so tier None: a requirement above it refuses before anything runs.
            require_tier(
                bound.require.as_ref(),
                unbounded(&bound, NotApplied::NoBoundingDriver),
            )?;
            return self.native.start(spec, berth);
        }
        if let Some(why) = unexpressible(&bound, self.page_bytes) {
            return Err(DriverError::Unexpressible(why.to_string()));
        }
        let inherited = inherited_nice();
        let mut prepared = self.native.prepare(spec, berth)?;
        let enclosure = lock(&self.enclosure);

        let LeafApplied {
            mut leaf,
            refused,
            mut notes,
            memory_max_held,
            held,
        } = match enclosure.not_delegated() {
            None => self.apply_leaf(&enclosure, spec, &bound),
            Some(_) => LeafApplied {
                leaf: None,
                refused: BTreeMap::new(),
                notes: BTreeMap::new(),
                memory_max_held: false,
                held: Vec::new(),
            },
        };
        let mut resources: Vec<ResourceEnforcement> = bound
            .resources()
            .into_iter()
            .map(|resource| {
                let in_leaf = leaf.is_some() && !refused.contains_key(&resource);
                ResourceEnforcement {
                    resource,
                    declared: bound.declared(resource),
                    applied: if in_leaf {
                        Applied::Leaf
                    } else {
                        fallback(
                            resource,
                            &bound,
                            outer_for(&self.chain, resource),
                            inherited,
                        )
                    },
                    leaf_refused: refused.get(&resource).copied(),
                    notes: if in_leaf {
                        notes.remove(&resource).unwrap_or_default()
                    } else {
                        Vec::new()
                    },
                    cpu_weight: (in_leaf && resource == BoundResource::CpuShare)
                        .then(|| weight_from_millis(bound.cpu_share_millis.unwrap_or(1000))),
                }
            })
            .collect();
        // A leaf that holds nothing is not joined. A leaf whose `memory.max` held is joined even
        // when another memory knob was refused: the ceiling still bounds the child, and a kill by
        // it is witnessed at the lower tier the record states.
        if leaf.is_some()
            && !memory_max_held
            && !resources
                .iter()
                .any(|resource| resource.applied == Applied::Leaf)
        {
            if let Some(name) = leaf.take() {
                let _ = enclosure.fs.rmdir(Path::new(&name));
            }
        }
        resources.sort_by_key(|resource| resource.resource);
        let tier = decide_tier(&resources);
        let no_leaf = match (&leaf, enclosure.not_delegated()) {
            (Some(_), _) => None,
            (None, Some(why)) => Some(why),
            (None, None) => refused.values().next().copied(),
        };
        let enforcement = Enforcement {
            tier: tier.clone(),
            resources,
            leaf: leaf.is_some(),
            no_leaf,
            refused_below: None,
            started_then_killed: false,
            withdrawn: None,
            // Same uid, the tree visible: the bound holds against a child that does not try to
            // leave it. Nothing here isolates.
            confinement: Confinement::Cooperative,
        };
        let enforcement = match require_tier(bound.require.as_ref(), enforcement) {
            Ok(enforcement) => enforcement,
            Err(refused) => {
                if let Some(name) = &leaf {
                    let _ = enclosure.fs.rmdir(Path::new(name));
                }
                return Err(refused);
            }
        };

        let join = match &leaf {
            Some(name) => match enclosure
                .fs
                .open_for_join(&Path::new(name).join("cgroup.procs"))
            {
                Ok(fd) => Some(fd),
                Err(error) => {
                    let _ = enclosure.fs.rmdir(Path::new(name));
                    return Err(DriverError::Spawn(format!(
                        "opening the child's leaf to join it: {error}"
                    )));
                }
            },
            None => None,
        };
        let applied = |resource| {
            enforcement
                .resources
                .iter()
                .find(|entry| entry.resource == resource)
                .map(|entry| entry.applied.clone())
        };
        let hook = PreExec {
            join_fd: join.as_ref().map(AsRawFd::as_raw_fd),
            parent: libc::pid_t::try_from(std::process::id()).unwrap_or(libc::pid_t::MAX),
            data_rlimit: (applied(BoundResource::Memory) == Some(Applied::Rlimit))
                .then(|| bound.memory_bytes.map(data_rlimit))
                .flatten(),
            nice: match applied(BoundResource::CpuShare) {
                Some(Applied::Nice { value }) => Some(value),
                _ => None,
            },
        };
        hook.install(&mut prepared.command);
        let before = leaf
            .as_deref()
            .map(|name| Self::events(&*enclosure.fs, name))
            .unwrap_or_default();
        // The guard is not held across the fork and exec, nor the leaf removal after it, as in
        // settle: a slow start must not stall a signal or a settle of another child.
        let fs = Arc::clone(&enclosure.fs);
        drop(enclosure);

        let started = launch(prepared);
        drop(join);
        let mut started = match started {
            Ok(started) => started,
            Err(error) => {
                if let Some(name) = &leaf {
                    remove_leaf(&*fs, name);
                }
                return Err(error);
            }
        };
        let memory_limit = leaf
            .as_ref()
            .and_then(|_| {
                planned_memory_max(&plan_writes(&bound, self.page_bytes).unwrap_or_default())
            })
            // The ceiling held even when another memory knob did not: a kill by it is still
            // witnessed, at the lower tier the child achieved.
            .filter(|_| memory_max_held);
        lock(&self.running).insert(
            started.pid,
            LeafRecord {
                name: spec.name.clone(),
                leaf,
                before,
                memory_limit,
                tier,
                ark_killed: false,
                held,
                left_leaf: false,
                enforcement: enforcement.clone(),
                seen: Vec::new(),
                reapplied: Vec::new(),
                contested: Vec::new(),
                unknown_looks: 0,
                killed: Vec::new(),
                required: spec
                    .quota
                    .as_ref()
                    .and_then(|quota| quota.require_tier.clone()),
            },
        );
        started.enforcement = Some(enforcement);
        Ok(started)
    }

    /// A bounded child is signalled as its whole tree. SIGKILL kills its leaf (`cgroup.kill`),
    /// which no process of the leaf escapes by forking; any other signal goes to its process
    /// group (the pre-exec hook made the child a group leader). Without a leaf, or when the
    /// leaf write fails, the group is signalled, then the child alone. The group reaches only the
    /// processes that stayed in it: a descendant that moved to a process group of its own (by
    /// `setsid` or `setpgid`) is reached by neither, and only a leaf's `cgroup.kill` takes it.
    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        self.note_membership(pid);
        let leaf = {
            let mut running = lock(&self.running);
            match running.get_mut(&pid) {
                None => return self.native.signal(pid, signal),
                Some(record) => {
                    if signal == libc::SIGKILL {
                        record.ark_killed = true;
                    }
                    record.leaf.clone()
                }
            }
        };
        let group = libc::pid_t::try_from(pid).unwrap_or(libc::pid_t::MAX);
        if signal == libc::SIGKILL {
            if let Some(leaf) = leaf {
                let fs = Arc::clone(&lock(&self.enclosure).fs);
                // BD8: what the leaf holds is read before the kill, to be reaped at settle.
                let killed = read_before_kill(&*fs, Path::new(&leaf), pid);
                if let Some(record) = lock(&self.running).get_mut(&pid) {
                    for k in killed {
                        if !record.killed.contains(&k) {
                            record.killed.push(k);
                        }
                    }
                }
                // The leaf takes every process still in it. A failed write is not the end of
                // the kill: the group and the child are killed below either way.
                let _ = fs.write(&Path::new(&leaf).join("cgroup.kill"), "1");
            }
            // The group always, leaf or none and whether the leaf write held: a descendant that
            // left the leaf, or a child that never had one, is still in the group the pre-exec
            // hook made. The pid itself is killed after it (harmless when it is already dead and
            // unreaped), for a child that left its own group.
            // SAFETY: killpg takes plain integers and has no memory effects.
            unsafe { libc::killpg(group, signal) };
        } else {
            // SAFETY: getpgid takes a plain integer and has no memory effects.
            let in_own_group = unsafe { libc::getpgid(group) } == group;
            // SAFETY: killpg takes plain integers and has no memory effects.
            if in_own_group && unsafe { libc::killpg(group, signal) } == 0 {
                return Ok(());
            }
            // The child left its own process group (or it is gone): the group, if it still
            // exists, holds only what the child left behind; the child is signalled directly.
            // SAFETY: as above.
            unsafe { libc::killpg(group, signal) };
        }
        self.native.signal(pid, signal)
    }

    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        self.note_membership(pid);
        self.native.stats(pid)
    }

    fn running_artifact_sha256(&self, pid: u32) -> Option<String> {
        self.native.running_artifact_sha256(pid)
    }

    fn recheck(&self, pid: u32) -> Option<Recheck> {
        let (name, leaf, held, enforcement) = {
            let running = lock(&self.running);
            let record = running.get(&pid)?;
            // A lowering is sticky: once the leaf holds nothing for the child, there is nothing
            // left to look at, and nothing found later raises it again.
            if !record.enforcement.leaf {
                return None;
            }
            (
                record.name.clone(),
                record.leaf.clone()?,
                record.held.clone(),
                record.enforcement.clone(),
            )
        };
        let (own, fs) = {
            let enclosure = lock(&self.enclosure);
            (enclosure.own.clone(), Arc::clone(&enclosure.fs))
        };
        let (seen, unread) = observe(&*fs, &leaf, &held, own.as_deref(), pid);
        if seen.presence == Presence::Unknown {
            // Only "not found" means gone: any other failed read is an unknown look, which
            // lowers nothing and withdraws nothing. Said the first time, counted at settle.
            let mut running = lock(&self.running);
            let record = running.get_mut(&pid)?;
            record.unknown_looks += 1;
            if record.unknown_looks == 1 {
                say(&format!(
                    "ark: {name}'s leaf could not be read ({}); nothing is judged from such a look \
                     and nothing is lowered",
                    unread.unwrap_or_default()
                ));
            }
            return None;
        }
        let drift = judge_drift(&held, &seen);
        if drift.is_empty() {
            // Every knob read as written: any run of put-backs ends here.
            if let Some(record) = lock(&self.running).get_mut(&pid) {
                record.contested.clear();
            }
            return None;
        }
        // Each lost resource with the reason that lowered it: a resource lowered in this look
        // records its own reason, never another's.
        let mut lost: Vec<(BoundResource, NoLeaf)> = Vec::new();
        let lose = |lost: &mut Vec<(BoundResource, NoLeaf)>, resource, why| {
            if !lost.iter().any(|(seen, _)| *seen == resource) {
                lost.push((resource, why));
            }
        };
        let mut put_back = Vec::new();
        for kind in &drift {
            match answer_drift(kind, &held) {
                Some(DriftAnswer::Reapply(write)) => {
                    let file = Path::new(&leaf).join(write.knob.file());
                    let held_again = fs.write(&file, &write.value).is_ok()
                        && fs
                            .read(&file)
                            .is_ok_and(|read| read_back_matches(&write, &read));
                    if held_again {
                        put_back.push(write.knob);
                    } else {
                        lose(
                            &mut lost,
                            write.knob.resource(),
                            NoLeaf::KnobRefused { knob: write.knob },
                        );
                    }
                }
                Some(DriftAnswer::LowerAll(reason)) => {
                    // The leaf itself holds nothing for the child: every resource it held is
                    // lost for that one reason.
                    lost = leaf_held(&enforcement)
                        .into_iter()
                        .map(|resource| (resource, reason))
                        .collect();
                    put_back.clear();
                    break;
                }
                None => {}
            }
        }
        let mut running = lock(&self.running);
        // Settled meanwhile: the death is the record now, and settle reads the leaf itself.
        let record = running.get_mut(&pid)?;
        for kind in drift {
            if !record.seen.contains(&kind) {
                record.seen.push(kind);
            }
        }
        // A knob not put back on this look read as written (or was lost): its run ends.
        record.contested.retain(|(knob, _)| put_back.contains(knob));
        for knob in put_back {
            if let Some((_, count)) = record.reapplied.iter_mut().find(|(seen, _)| *seen == knob) {
                *count += 1;
            } else {
                say(&format!(
                    "ark: {name}'s {} changed in its leaf while it ran and was put back",
                    knob.file()
                ));
                record.reapplied.push((knob, 1));
            }
            let run = match record.contested.iter_mut().find(|(seen, _)| *seen == knob) {
                Some((_, run)) => {
                    *run += 1;
                    *run
                }
                None => {
                    record.contested.push((knob, 1));
                    1
                }
            };
            if is_contested(run) {
                // Put back whenever ark looked, changed between: the bound is mostly not in force.
                // Said once, in the lowering's line below.
                lose(&mut lost, knob.resource(), NoLeaf::KnobContested { knob });
            }
        }
        let why = deciding_cause(&record.enforcement, &lost, record.required.as_ref())?;
        let lowered = lower_each(&record.enforcement, &lost);
        let lost_resources: Vec<BoundResource> =
            lost.iter().map(|(resource, _)| *resource).collect();
        if lost_resources.contains(&BoundResource::Memory) {
            // The ceiling no longer holds: a later kill is never promoted to the bound's.
            record.memory_limit = None;
        }
        record
            .held
            .retain(|write| !lost_resources.contains(&write.knob.resource()));
        if lost.iter().any(|(_, why)| *why == NoLeaf::LeftLeaf) {
            record.left_leaf = true;
        }
        record
            .contested
            .retain(|(knob, _)| !lost_resources.contains(&knob.resource()));
        record.tier = lowered.tier.clone();
        record.enforcement = lowered.clone();
        let causes = lost
            .iter()
            .map(|(resource, cause)| match cause {
                NoLeaf::KnobContested { knob } => format!(
                    "{resource:?}: {} contested, put back on {} consecutive looks",
                    knob.file(),
                    ark_core::drift::CONTESTED_TICKS
                ),
                other => format!("{resource:?}: {other:?}"),
            })
            .collect::<Vec<_>>()
            .join(", ");
        say(&format!(
            "ark: {name}'s bound no longer holds ({why:?}; per resource: {causes}); it now runs \
             at {}",
            lowered.summary()
        ));
        Some(Recheck {
            enforcement: lowered,
            why,
        })
    }

    fn settle(&self, pid: u32, class: ExitClass) -> Settled {
        let record = lock(&self.running).remove(&pid);
        self.settle_record(pid, class, record)
    }
    fn reap_and_settle(
        &self,
        pid: u32,
    ) -> Result<(Settled, ProcessSample), crate::reaper::ReapError> {
        self.reap_using(pid, crate::reaper::reap_with_rusage)
    }
}
impl BoundingDriver {
    fn reap_using(
        &self,
        pid: u32,
        reap: impl FnOnce(u32) -> Result<(ExitClass, ProcessSample), crate::reaper::ReapError>,
    ) -> Result<(Settled, ProcessSample), crate::reaper::ReapError> {
        // The kernel still owns the zombie's pid. No map guard spans wait4 or cleanup.
        let record = lock(&self.running).remove(&pid);
        let (class, sample) = reap(pid)?;
        Ok((self.settle_record(pid, class, record), sample))
    }
    fn settle_record(&self, pid: u32, class: ExitClass, record: Option<LeafRecord>) -> Settled {
        let Some(record) = record else {
            return Settled {
                class,
                breach: None,
                leaf: LeafEnd::NoLeaf,
            };
        };
        let Some(leaf) = record.leaf else {
            return Settled {
                class,
                breach: None,
                leaf: LeafEnd::NoLeaf,
            };
        };
        // The filesystem handle only: draining a leaf never holds the enclosure lock.
        let fs = Arc::clone(&lock(&self.enclosure).fs);
        // The child is gone; whatever it left in its leaf, or in cgroups it made below it (a
        // nested ark does), goes with it. "Anything left" is the leaf's `populated`, which
        // covers descendants; the count is of every process in the subtree.
        let remained = subtree_procs(&*fs, Path::new(&leaf));
        let mut killed = record.killed.clone();
        if remained > 0 || populated(&*fs, Path::new(&leaf)).is_some_and(|count| count > 0) {
            // BD8: read before the kill, as at a SIGKILL.
            for k in read_before_kill(&*fs, Path::new(&leaf), pid) {
                if !killed.contains(&k) {
                    killed.push(k);
                }
            }
            let _ = fs.write(&Path::new(&leaf).join("cgroup.kill"), "1");
        }
        if !killed.is_empty() {
            let supervised: Vec<u32> = lock(&self.running).keys().copied().collect();
            reap_killed(&record.name, &killed, &supervised, LEAF_DRAIN);
        }
        let after = Self::events(&*fs, &leaf);
        let (class, mut breach) = classify_exit(
            class,
            &record.before,
            &after,
            record.memory_limit,
            &record.tier,
            record.ark_killed,
            self.page_bytes,
        );
        if record.unknown_looks > 0 {
            say(&format!(
                "ark: {}'s leaf could not be read on {} look(s) while it ran; nothing was judged \
                 from them",
                record.name, record.unknown_looks
            ));
        }
        let mut drift = Self::drift(&*fs, &leaf, &record.held, record.left_leaf);
        // What a recheck saw while the child ran happened, whether or not it was put back.
        for kind in &record.seen {
            if !drift.contains(kind) {
                drift.push(kind.clone());
            }
        }
        for (knob, count) in &record.reapplied {
            if *count > 1 {
                say(&format!(
                    "ark: {}'s {} was put back {count} times while it ran",
                    record.name,
                    knob.file()
                ));
            }
        }
        // The peak is the evidence of what the leaf held: above the planned memory.max, the bound
        // was exceeded while the child ran, whatever the knob reads now.
        // A few pages past it beside a kill is the kernel's own overshoot, not drift.
        if let (Some(limit), Some(peak)) = (record.memory_limit, after.peak) {
            if peak_over_bound(limit, peak, self.page_bytes) {
                drift.push(Drift::PeakOverBound);
            }
        }
        if !drift.is_empty() {
            say!(
                "ark: the bound of {} drifted while it ran: {drift:?}",
                record.name
            );
            breach.get_or_insert_with(Breach::quiet).drift = drift;
        }
        if let Some(breach) = breach.as_mut() {
            breach.memory_peak = record.memory_limit.and(after.peak);
        }
        if remained > 0 {
            breach.get_or_insert_with(Breach::quiet).remained = remained;
            say!(
                "ark: {remained} process(es) remained in the leaf of {} after it exited and were killed with the leaf",
                record.name
            );
        }
        let mut leaf = remove_leaf(&*fs, &leaf);
        if leaf == LeafEnd::Gone {
            say(&format!(
                "ark: the leaf of {} was already gone",
                record.name
            ));
        }
        if leaf == LeafEnd::Left {
            say(&format!(
                "ark: could not remove the leaf of {}",
                record.name
            ));
        }
        if record.left_leaf {
            say(&format!(
                "ark: {} left its leaf before the stop",
                record.name
            ));
            leaf = LeafEnd::Left;
        }
        Settled {
            class,
            breach,
            leaf,
        }
    }
}

/// One look at a running child's leaf: whether it exists, each held knob as it reads now, and
/// where the child is (unknown when ark does not know its own cgroup's path, or the membership
/// could not be read). Only a read that fails with "not found" makes the leaf
/// [`Presence::Gone`]; any other failed read, of `cgroup.procs` or of a held knob, makes the
/// whole look [`Presence::Unknown`], with the error's text beside it.
fn observe(
    fs: &dyn CgroupFs,
    leaf: &str,
    held: &[KnobWrite],
    own: Option<&str>,
    pid: u32,
) -> (LeafObservation, Option<String>) {
    let mut unread = None;
    let presence = match fs.read(&Path::new(leaf).join("cgroup.procs")) {
        Ok(_) => Presence::Exists,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Presence::Gone,
        Err(error) => {
            unread = Some(error.to_string());
            Presence::Unknown
        }
    };
    let mut knobs = Vec::new();
    for write in held {
        let text = match fs.read(&Path::new(leaf).join(write.knob.file())) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                unread.get_or_insert_with(|| error.to_string());
                None
            }
        };
        knobs.push((write.knob, text));
    }
    let presence = if presence == Presence::Exists && unread.is_some() {
        Presence::Unknown
    } else {
        presence
    };
    let member = match (own, fs.membership(pid)) {
        (Some(own), Some(now)) if still_in(&now, own, leaf) => Membership::InLeaf,
        (Some(_), Some(_)) => Membership::Elsewhere,
        _ => Membership::Unknown,
    };
    (
        LeafObservation {
            presence,
            knobs,
            member,
        },
        unread,
    )
}

/// Ark's own cgroup (`<own>`, as `/proc` shows it) from where its self-move landed: `now` is
/// `<own>/<supervisor>`. Anything else (a fixture, a move that did not land) gives no path.
fn own_path_from(now: &str, supervisor: &str) -> Option<String> {
    let now = now.trim_end_matches('/');
    let own = now.strip_suffix(supervisor)?.strip_suffix('/')?;
    Some(own.to_string())
}

/// Whether a process whose cgroup is `now` is still in the child leaf `name` that ark made in
/// `own` (ark's own cgroup, as `/proc` shows it).
fn still_in(now: &str, own: &str, name: &str) -> bool {
    in_leaf(now, &format!("{}/{name}", own.trim_end_matches('/')))
}

/// Whether a process whose cgroup (from `/proc/<pid>/cgroup`) is `now` is still in the leaf whose
/// full path is `leaf`: the leaf itself, or a cgroup below it, which the child may make inside its
/// own leaf without leaving it. The comparison is of full paths (equal, or `now` starts with
/// `<leaf>/`); a cgroup elsewhere that carries the leaf's name is not the leaf.
fn in_leaf(now: &str, leaf: &str) -> bool {
    let now = now.trim_end_matches('/');
    let leaf = leaf.trim_end_matches('/');
    now == leaf
        || now
            .strip_prefix(leaf)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Read a pid's unified cgroup path from `/proc/<pid>/cgroup` (tests and diagnostics only).
pub fn cgroup_of(pid: u32) -> Option<String> {
    let mut text = String::new();
    fs::File::open(format!("/proc/{pid}/cgroup"))
        .ok()?
        .read_to_string(&mut text)
        .ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("0::").map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_core::{
        enforce::{CgroupKnob, OuterEnforcer},
        limits::{Boundary, Enforcer, Governed, Governing, Hard, Knob, Level, Reading, Unseen},
        manifest::{ArtifactRef, ProcessQuota, StdinSource},
    };

    const MIB: u64 = 1024 * 1024;
    const SHELL: &str = "/bin/sh";

    /// A fixture `<own>`: this test process alone in it, delegated, offering three controllers.
    fn own(procs: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (file, text) in [
            ("cgroup.procs", procs),
            ("cgroup.controllers", "cpuset cpu io memory pids\n"),
            ("cgroup.subtree_control", ""),
            ("cgroup.type", "domain\n"),
        ] {
            fs::write(dir.path().join(file), text).unwrap();
        }
        dir
    }

    fn berth(data_root: &Path) -> Berth {
        Berth {
            data_root: data_root.to_path_buf(),
            artifacts: BTreeMap::from([("child".to_string(), PathBuf::from(SHELL))]),
            ..Berth::default()
        }
    }

    fn spec(quota: Option<ProcessQuota>) -> ChildSpec {
        ChildSpec {
            name: "child".into(),
            artifact: ArtifactRef::Pinned {
                cid: None,
                sha256: crate::native::sha256_file(Path::new(SHELL)).unwrap(),
                bytes: None,
            },
            argv: vec!["{artifact}".into(), "-c".into(), "exit 0".into()],
            stdin: StdinSource::Null,
            quota,
            ..ChildSpec::default()
        }
    }

    fn quiet_chain() -> LimitChain {
        LimitChain {
            hard: Hard {
                memory_bytes: Some(8 << 30),
                cores: Some(8),
                cores_source: ark_core::limits::CoresSource::CpuInfo,
                virtual_machine: Some(false),
            },
            boundaries: Vec::new(),
            cgroup: CgroupState::V1Only,
            governing: Governing {
                memory: None,
                cpu_millis: None,
                pids: None,
            },
        }
    }

    /// This berth's lock, which a test holds as ark would.
    fn berth_lock(data: &Path) -> BerthLock {
        BerthLock::take(&berth(data))
            .unwrap()
            .expect("the berth lock is free in a fresh data root")
    }

    fn established(dir: &tempfile::TempDir, data: &Path) -> Enclosure {
        Enclosure::establish(
            Box::new(DirFs::fixture(dir.path().to_path_buf())),
            std::process::id(),
            &berth(data),
            berth_lock(data),
        )
    }

    /// This berth's child leaves (the supervisor leaf excluded).
    fn leaves(dir: &tempfile::TempDir, data: &Path) -> Vec<String> {
        let prefix = leaf_prefix(&berth(data));
        let mut out: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(&prefix) && !name.ends_with("supervisor"))
            .collect();
        out.sort();
        out
    }

    /// The leaf of the `n`th child this run started.
    fn leaf_of(dir: &tempfile::TempDir, data: &Path, n: u64) -> PathBuf {
        let suffix = format!("-child-{n}");
        let name = leaves(dir, data)
            .into_iter()
            .find(|name| name.ends_with(&suffix))
            .unwrap_or_else(|| panic!("no leaf for child {n}"));
        dir.path().join(name)
    }

    #[test]
    fn an_already_missing_leaf_does_not_wait_for_drain() {
        let dir = own(&format!("{}\n", std::process::id()));
        let fs = DirFs::fixture(dir.path().to_owned());
        let start = Instant::now();
        assert_eq!(remove_leaf(&fs, "already-gone"), LeafEnd::Gone);
        assert!(start.elapsed() < LEAF_DRAIN / 2);
    }

    #[test]
    fn a_dedicated_delegated_cgroup_moves_ark_first_then_enables_controllers() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let mut enclosure = established(&dir, data.path());
        assert_eq!(enclosure.not_delegated(), None);
        let prefix = leaf_prefix(&berth(data.path()));
        let supervisor = dir.path().join(format!("{prefix}supervisor"));
        assert_eq!(
            fs::read_to_string(supervisor.join("cgroup.procs")).unwrap(),
            std::process::id().to_string()
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("cgroup.subtree_control")).unwrap(),
            "+memory +pids +cpu"
        );
        assert_eq!(
            enclosure.enabled().iter().cloned().collect::<Vec<_>>(),
            vec!["cpu", "memory", "pids"]
        );
        enclosure.release().unwrap();
        assert!(!supervisor.exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("cgroup.subtree_control")).unwrap(),
            "-cpu -memory -pids"
        );
    }

    #[test]
    fn a_shared_or_foreign_or_threaded_cgroup_is_never_reorganised() {
        let data = tempfile::tempdir().unwrap();
        let shared = own(&format!("{}\n4242\n4343\n", std::process::id()));
        let enclosure = established(&shared, data.path());
        assert_eq!(enclosure.not_delegated(), Some(NoLeaf::Shared));
        drop(enclosure);
        assert_eq!(
            fs::read_to_string(shared.path().join("cgroup.subtree_control")).unwrap(),
            "",
            "nothing written in a shared cgroup"
        );
        assert_eq!(
            fs::read_dir(shared.path())
                .unwrap()
                .filter(|e| e.as_ref().unwrap().path().is_dir())
                .count(),
            0
        );

        let foreign = own(&format!("{}\n", std::process::id()));
        fs::create_dir(foreign.path().join("someone-else")).unwrap();
        assert_eq!(
            established(&foreign, data.path()).not_delegated(),
            Some(NoLeaf::ForeignChildren)
        );

        let threaded = own(&format!("{}\n", std::process::id()));
        fs::write(threaded.path().join("cgroup.type"), "domain threaded\n").unwrap();
        assert_eq!(
            established(&threaded, data.path()).not_delegated(),
            Some(NoLeaf::NotDomain)
        );
    }

    #[test]
    fn leaves_of_a_dead_ark_of_this_berth_are_killed_removed_and_counted_under_the_lock() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let fixture = DirFs::fixture(dir.path().to_path_buf());
        fixture
            .mkdir(Path::new(&format!("{prefix}0123456789ab-child-0")))
            .unwrap();
        fixture
            .mkdir(Path::new(&format!("{prefix}0123456789ab-child-1")))
            .unwrap();
        let busy = dir.path().join(format!("{prefix}0123456789ab-child-1"));
        fs::write(busy.join("cgroup.procs"), "777\n").unwrap();
        fs::write(busy.join("cgroup.events"), "populated 1\nfrozen 0\n").unwrap();
        let enclosure = established(&dir, data.path());
        assert_eq!(enclosure.not_delegated(), None);
        assert!(
            leaves(&dir, data.path()).is_empty(),
            "both stale leaves removed"
        );
        assert_eq!(enclosure.stale_killed(), 1);
        assert_eq!(enclosure.stale_removed(), 2);
        assert_eq!(enclosure.stale_left(), 0);
    }

    #[test]
    fn the_berth_lock_is_private_to_the_user() {
        let data = tempfile::tempdir().unwrap();
        let held = berth_lock(data.path());
        let dir = data.path().join("ark/enclosure");
        let mode = |path: &Path| fs::symlink_metadata(path).unwrap().mode() & 0o7777;
        assert_eq!(mode(&dir), 0o700, "the lock directory");
        assert_eq!(mode(&dir.join("enclosure.lock")), 0o600, "the lock file");
        // Contended: no second holder, and the holder's pid is what /proc/locks gives.
        assert!(BerthLock::take(&berth(data.path())).unwrap().is_none());
        assert_eq!(
            BerthLock::holder(&berth(data.path())),
            Some(std::process::id())
        );
        drop(held);
        assert_eq!(BerthLock::holder(&berth(data.path())), None);

        // A lock directory made wider by someone is narrowed when it is this user's.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(
            dir.join("enclosure.lock"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        drop(berth_lock(data.path()));
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join("enclosure.lock")), 0o600);
    }

    #[test]
    fn a_berth_lock_through_a_symlink_is_refused() {
        // The lock file is a symlink: it is never followed.
        let data = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let target = elsewhere.path().join("target");
        fs::write(&target, "untouched").unwrap();
        fs::create_dir_all(data.path().join("ark/enclosure")).unwrap();
        std::os::unix::fs::symlink(&target, data.path().join("ark/enclosure/enclosure.lock"))
            .unwrap();
        assert!(BerthLock::take(&berth(data.path())).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "untouched");

        // The lock directory is a symlink: refused too, and nothing is made through it.
        let data = tempfile::tempdir().unwrap();
        fs::create_dir(data.path().join("ark")).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), data.path().join("ark/enclosure")).unwrap();
        assert!(BerthLock::take(&berth(data.path())).is_err());
        assert!(!elsewhere.path().join("enclosure.lock").exists());
    }

    #[test]
    fn the_berth_lock_leaves_the_spool_root_as_it_found_it() {
        // `<data_root>/ark/` is also the spool and log root, read by an ingester that may run
        // under another uid or group: the lock never narrows it.
        let data = tempfile::tempdir().unwrap();
        let spool = data.path().join("ark");
        fs::create_dir(&spool).unwrap();
        fs::set_permissions(&spool, fs::Permissions::from_mode(0o750)).unwrap();
        let held = BerthLock::take(&berth(data.path())).unwrap();
        assert!(held.is_some());
        let mode = fs::symlink_metadata(&spool).unwrap().mode() & 0o7777;
        assert_eq!(mode, 0o750, "the spool root's mode");
        drop(held);

        // A spool root that is a symlink to a real directory (a volume) still yields a lock, in
        // the directory it points to.
        let data = tempfile::tempdir().unwrap();
        let volume = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(volume.path(), data.path().join("ark")).unwrap();
        let held = BerthLock::take(&berth(data.path())).unwrap();
        assert!(held.is_some());
        assert!(volume.path().join("enclosure/enclosure.lock").is_file());
        drop(held);

        // A lock file an earlier build left beside the spool is ignored, never taken or changed.
        let data = tempfile::tempdir().unwrap();
        fs::create_dir(data.path().join("ark")).unwrap();
        let old = data.path().join("ark/enclosure.lock");
        fs::write(&old, "").unwrap();
        fs::set_permissions(&old, fs::Permissions::from_mode(0o644)).unwrap();
        let held = BerthLock::take(&berth(data.path())).unwrap();
        assert!(held.is_some());
        assert_eq!(fs::metadata(&old).unwrap().mode() & 0o7777, 0o644);
        assert_eq!(
            BerthLock::holder(&berth(data.path())),
            Some(std::process::id())
        );
        drop(held);
    }

    #[test]
    fn a_berth_lock_not_owned_by_this_user_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let file = data.path().join("file");
        fs::write(&file, "").unwrap();
        let meta = fs::metadata(&file).unwrap();
        // SAFETY: geteuid has no preconditions.
        let me = unsafe { libc::geteuid() };
        assert!(refuse_unless_owned(&meta, me).is_ok());
        let refused = refuse_unless_owned(&meta, me.wrapping_add(1)).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn without_proof_of_this_berths_lock_nothing_is_touched() {
        let data = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        // A populated leaf a dead ark of this berth left, which establishment under the lock
        // would kill and remove.
        let stale = format!("{prefix}0123456789ab-child-0");
        let seed = |dir: &Path| {
            DirFs::fixture(dir.to_path_buf())
                .mkdir(Path::new(&stale))
                .unwrap();
            fs::write(dir.join(&stale).join("cgroup.procs"), "4242\n").unwrap();
            fs::write(
                dir.join(&stale).join("cgroup.events"),
                "populated 1\nfrozen 0\n",
            )
            .unwrap();
        };
        let untouched = |dir: &Path| {
            assert!(dir.join(&stale).is_dir(), "the stale leaf was removed");
            assert_eq!(
                fs::read_to_string(dir.join(&stale).join("cgroup.kill")).unwrap(),
                "",
                "the stale leaf was killed"
            );
            assert_eq!(
                fs::read_to_string(dir.join(&stale).join("cgroup.procs")).unwrap(),
                "4242\n"
            );
            assert_eq!(
                fs::read_to_string(dir.join("cgroup.subtree_control")).unwrap(),
                ""
            );
            assert_eq!(
                fs::read_to_string(dir.join("cgroup.procs")).unwrap(),
                format!("{}\n", std::process::id()),
                "nobody was moved"
            );
            let dirs: Vec<String> = fs::read_dir(dir)
                .unwrap()
                .map(|entry| entry.unwrap())
                .filter(|entry| entry.path().is_dir())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(dirs, vec![stale.clone()], "no leaf was made");
        };

        // A lock, but another berth's.
        let dir = own(&format!("{}\n", std::process::id()));
        seed(dir.path());
        let enclosure = Enclosure::establish(
            Box::new(DirFs::fixture(dir.path().to_path_buf())),
            std::process::id(),
            &berth(data.path()),
            berth_lock(elsewhere.path()),
        );
        assert_eq!(enclosure.not_delegated(), Some(NoLeaf::NoBerthLock));
        drop(enclosure);
        untouched(dir.path());

        // While one holder has this berth's lock, a second cannot take it.
        let held = berth_lock(data.path());
        assert!(BerthLock::take(&berth(data.path())).unwrap().is_none());
        drop(held);

        // No lock at all, on a unified chain whose own level IS the seeded cgroup: the only thing
        // missing is the lock, and nothing is touched.
        let root = tempfile::tempdir().unwrap();
        let own_dir = root.path().join("x.slice").join("ark-own.scope");
        fs::create_dir_all(&own_dir).unwrap();
        for (file, text) in [
            ("cgroup.procs", format!("{}\n", std::process::id())),
            (
                "cgroup.controllers",
                "cpuset cpu io memory pids\n".to_string(),
            ),
            ("cgroup.subtree_control", String::new()),
            ("cgroup.type", "domain\n".to_string()),
        ] {
            fs::write(own_dir.join(file), text).unwrap();
        }
        seed(&own_dir);
        let mut chain = quiet_chain();
        chain.cgroup = CgroupState::Unified {
            leaf: "/x.slice/ark-own.scope".into(),
            v1_held: BTreeSet::new(),
            ancestors_hidden: false,
        };
        chain.boundaries.push(Boundary {
            kind: BoundaryKind::ClusterWorkload,
            enforcer: Enforcer::Unknown,
            source: own_dir.clone(),
            writable: Some(true),
            memory_max: Reading::NoLimit,
            memory_high: Reading::NoLimit,
            cpu_quota_millis: Reading::NoLimit,
            cpuset_cpus: Reading::NoLimit,
            pids_max: Reading::NoLimit,
        });
        let sensed = Enclosure::sense(&chain, &berth(data.path()), None);
        assert_eq!(
            sensed.not_delegated(),
            Some(NoLeaf::NoBerthLock),
            "the chain resolved to the seeded cgroup; only the lock was missing"
        );
        drop(sensed);
        untouched(&own_dir);
    }

    #[test]
    fn another_process_in_this_berths_supervisor_leaf_makes_the_cgroup_shared() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let fixture = DirFs::fixture(dir.path().to_path_buf());
        fixture
            .mkdir(Path::new(&format!("{prefix}supervisor")))
            .unwrap();
        fs::write(
            dir.path().join(format!("{prefix}supervisor/cgroup.procs")),
            "4242\n",
        )
        .unwrap();
        let enclosure = established(&dir, data.path());
        assert_eq!(enclosure.not_delegated(), Some(NoLeaf::Shared));
        assert_eq!(
            fs::read_to_string(dir.path().join(format!("{prefix}supervisor/cgroup.procs")))
                .unwrap(),
            "4242\n",
            "nobody was moved"
        );
    }

    #[test]
    fn release_disables_nothing_while_a_leaf_is_populated_and_exactly_what_is_listed_after_a_failed_enable(
    ) {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let mut enclosure = established(&dir, data.path());
        let prefix = leaf_prefix(&berth(data.path()));
        let busy = format!("{prefix}{}-child-9", enclosure.nonce);
        enclosure.fs.mkdir(Path::new(&busy)).unwrap();
        fs::write(
            dir.path().join(&busy).join("cgroup.events"),
            "populated 1\nfrozen 0\n",
        )
        .unwrap();
        let why = enclosure.release().unwrap_err();
        assert!(why.contains("1 leaf"), "{why}");
        assert_eq!(
            fs::read_to_string(dir.path().join("cgroup.subtree_control")).unwrap(),
            "+memory +pids +cpu",
            "nothing disabled while a leaf holds a process"
        );
        fs::write(
            dir.path().join(&busy).join("cgroup.events"),
            "populated 0\nfrozen 0\n",
        )
        .unwrap();
        enclosure.release().unwrap();
        drop(enclosure);

        // An enable that fails part-way: release disables exactly what the kernel lists.
        struct EnableFails(DirFs);
        impl CgroupFs for EnableFails {
            fn read(&self, rel: &Path) -> io::Result<String> {
                self.0.read(rel)
            }
            fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
                if rel == Path::new("cgroup.subtree_control") && value.starts_with('+') {
                    self.0.write(rel, "+memory")?;
                    return Err(io::Error::from_raw_os_error(libc::EINVAL));
                }
                self.0.write(rel, value)
            }
            fn mkdir(&self, rel: &Path) -> io::Result<()> {
                self.0.mkdir(rel)
            }
            fn rmdir(&self, rel: &Path) -> io::Result<()> {
                self.0.rmdir(rel)
            }
            fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
                self.0.child_dirs(rel)
            }
            fn writable(&self, rel: &Path) -> bool {
                self.0.writable(rel)
            }
            fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
                self.0.open_for_join(rel)
            }
        }
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let mut enclosure = Enclosure::establish(
            Box::new(EnableFails(DirFs::fixture(dir.path().to_path_buf()))),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
        );
        assert_eq!(enclosure.not_delegated(), Some(NoLeaf::EnableFailed));
        enclosure.release().unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("cgroup.subtree_control")).unwrap(),
            "-memory"
        );
    }

    /// When `cgroup.subtree_control` cannot be read before ark enables, ark does not know which
    /// controllers it turned on, so release turns none off: never a controller that may have been
    /// the parent's.
    #[test]
    fn release_disables_nothing_when_what_was_on_before_could_not_be_read() {
        struct FirstControlReadFails(DirFs, std::sync::atomic::AtomicBool);
        impl CgroupFs for FirstControlReadFails {
            fn read(&self, rel: &Path) -> io::Result<String> {
                if rel == Path::new("cgroup.subtree_control")
                    && !self.1.swap(true, std::sync::atomic::Ordering::SeqCst)
                {
                    return Err(io::Error::from_raw_os_error(libc::EIO));
                }
                self.0.read(rel)
            }
            fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
                self.0.write(rel, value)
            }
            fn mkdir(&self, rel: &Path) -> io::Result<()> {
                self.0.mkdir(rel)
            }
            fn rmdir(&self, rel: &Path) -> io::Result<()> {
                self.0.rmdir(rel)
            }
            fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
                self.0.child_dirs(rel)
            }
            fn writable(&self, rel: &Path) -> bool {
                self.0.writable(rel)
            }
            fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
                self.0.open_for_join(rel)
            }
        }
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let mut enclosure = Enclosure::establish(
            Box::new(FirstControlReadFails(
                DirFs::fixture(dir.path().to_path_buf()),
                std::sync::atomic::AtomicBool::new(false),
            )),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
        );
        assert_eq!(enclosure.not_delegated(), None);
        assert!(
            enclosure.enabled().contains("memory"),
            "the leaves still have the controllers"
        );
        enclosure.release().unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("cgroup.subtree_control")).unwrap(),
            "+memory +pids +cpu",
            "nothing is turned off when ark does not know what it turned on"
        );
    }

    #[test]
    fn release_disables_only_the_controllers_this_ark_enabled() {
        // `memory` was on when ark arrived: it is the parent's, and stays on.
        let dir = own(&format!("{}\n", std::process::id()));
        fs::write(dir.path().join("cgroup.subtree_control"), "memory\n").unwrap();
        let data = tempfile::tempdir().unwrap();
        let mut enclosure = established(&dir, data.path());
        assert_eq!(enclosure.not_delegated(), None);
        assert!(
            enclosure.enabled().contains("memory"),
            "a controller already on is still available to ark's leaves"
        );
        enclosure.release().unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("cgroup.subtree_control")).unwrap(),
            "-cpu -pids",
            "only what ark itself turned on is turned off"
        );
    }

    #[test]
    fn a_failed_self_move_removes_the_supervisor_leaf_it_made() {
        struct MoveFails(DirFs);
        impl CgroupFs for MoveFails {
            fn read(&self, rel: &Path) -> io::Result<String> {
                self.0.read(rel)
            }
            fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
                if rel.ends_with("cgroup.procs") && rel != Path::new("cgroup.procs") {
                    return Err(io::Error::from_raw_os_error(libc::EACCES));
                }
                self.0.write(rel, value)
            }
            fn mkdir(&self, rel: &Path) -> io::Result<()> {
                self.0.mkdir(rel)
            }
            fn rmdir(&self, rel: &Path) -> io::Result<()> {
                self.0.rmdir(rel)
            }
            fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
                self.0.child_dirs(rel)
            }
            fn writable(&self, rel: &Path) -> bool {
                self.0.writable(rel)
            }
            fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
                self.0.open_for_join(rel)
            }
        }
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let enclosure = Enclosure::establish(
            Box::new(MoveFails(DirFs::fixture(dir.path().to_path_buf()))),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
        );
        assert_eq!(enclosure.not_delegated(), Some(NoLeaf::SelfMoveFailed));
        let left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            left.is_empty(),
            "the supervisor leaf it made is gone: {left:?}"
        );
    }

    /// The self-move's write took but its read-back failed: ark asks where it now is, and keeps
    /// the supervisor leaf when it is in it; when it is not there, the move failed as before.
    #[test]
    fn a_self_move_whose_read_back_failed_is_judged_by_where_ark_now_is() {
        struct ReadBackFails(DirFs, bool);
        impl CgroupFs for ReadBackFails {
            fn read(&self, rel: &Path) -> io::Result<String> {
                if rel.ends_with("cgroup.procs") && rel != Path::new("cgroup.procs") {
                    return Err(io::Error::from_raw_os_error(libc::EIO));
                }
                self.0.read(rel)
            }
            fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
                self.0.write(rel, value)
            }
            fn mkdir(&self, rel: &Path) -> io::Result<()> {
                self.0.mkdir(rel)
            }
            fn rmdir(&self, rel: &Path) -> io::Result<()> {
                self.0.rmdir(rel)
            }
            fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
                self.0.child_dirs(rel)
            }
            fn writable(&self, rel: &Path) -> bool {
                self.0.writable(rel)
            }
            fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
                self.0.open_for_join(rel)
            }
            fn membership(&self, _pid: u32) -> Option<String> {
                // In the supervisor leaf the write made, or (the second case) still where it was.
                let supervisor = self
                    .0
                    .child_dirs(Path::new(""))
                    .ok()?
                    .into_iter()
                    .find(|name| name.ends_with("supervisor"))?;
                Some(if self.1 {
                    format!("/fixture-own/{supervisor}")
                } else {
                    "/fixture-own".to_string()
                })
            }
        }
        for arrived in [true, false] {
            let dir = own(&format!("{}\n", std::process::id()));
            let data = tempfile::tempdir().unwrap();
            let enclosure = Enclosure::establish(
                Box::new(ReadBackFails(
                    DirFs::fixture(dir.path().to_path_buf()),
                    arrived,
                )),
                std::process::id(),
                &berth(data.path()),
                berth_lock(data.path()),
            );
            if arrived {
                assert_eq!(enclosure.not_delegated(), None);
                assert_eq!(enclosure.own.as_deref(), Some("/fixture-own"));
            } else {
                assert_eq!(enclosure.not_delegated(), Some(NoLeaf::SelfMoveFailed));
            }
            drop(enclosure);
        }
    }

    #[test]
    fn two_runs_of_one_berth_never_share_a_child_leaf_name() {
        let data = tempfile::tempdir().unwrap();
        let first = {
            let dir = own(&format!("{}\n", std::process::id()));
            let enclosure = established(&dir, data.path());
            let nonce = enclosure.nonce.clone();
            drop(enclosure);
            drop(dir);
            nonce
        };
        let dir = own(&format!("{}\n", std::process::id()));
        let second = established(&dir, data.path()).nonce.clone();
        assert_ne!(first, second);
        assert_eq!(first.len(), 12);
    }

    #[test]
    fn a_child_whose_membership_reads_outside_its_leaf_is_named_as_left() {
        // Membership read through the enclosure's filesystem, as ark reads it: below the child's
        // own leaf is still in it; a cgroup of the leaf's name elsewhere, or ark's own cgroup, is
        // not.
        struct Placed(DirFs, &'static str);
        impl CgroupFs for Placed {
            fn read(&self, rel: &Path) -> io::Result<String> {
                self.0.read(rel)
            }
            fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
                self.0.write(rel, value)
            }
            fn mkdir(&self, rel: &Path) -> io::Result<()> {
                self.0.mkdir(rel)
            }
            fn rmdir(&self, rel: &Path) -> io::Result<()> {
                self.0.rmdir(rel)
            }
            fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
                self.0.child_dirs(rel)
            }
            fn writable(&self, rel: &Path) -> bool {
                self.0.writable(rel)
            }
            fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
                self.0.open_for_join(rel)
            }
            fn membership(&self, pid: u32) -> Option<String> {
                let names = self.0.child_dirs(Path::new("")).ok()?;
                let supervisor = names.iter().find(|name| name.ends_with("supervisor"))?;
                if pid == std::process::id() {
                    return Some(format!("/fixture-own/{supervisor}"));
                }
                let leaf = names.iter().find(|name| name.contains("-child-"))?;
                Some(match self.1 {
                    "below" => format!("/fixture-own/{leaf}/inner"),
                    "same-name-elsewhere" => format!("/fixture-own/{supervisor}/{leaf}"),
                    _ => "/fixture-own".to_string(),
                })
            }
        }
        for (place, left) in [
            ("below", false),
            ("same-name-elsewhere", true),
            ("own-cgroup", true),
        ] {
            let dir = own(&format!("{}\n", std::process::id()));
            let data = tempfile::tempdir().unwrap();
            let enclosure = Enclosure::establish(
                Box::new(Placed(DirFs::fixture(dir.path().to_path_buf()), place)),
                std::process::id(),
                &berth(data.path()),
                berth_lock(data.path()),
            );
            assert_eq!(enclosure.not_delegated(), None);
            assert_eq!(enclosure.own.as_deref(), Some("/fixture-own"));
            let driver = BoundingDriver::with(enclosure, None, quiet_chain());
            let started = driver
                .start(
                    &spec(Some(ProcessQuota {
                        pids_max: Some(16),
                        ..ProcessQuota::default()
                    })),
                    &berth(data.path()),
                )
                .unwrap();
            // A stats read is one of the moments ark looks at where the child is.
            let _ = driver.stats(started.pid);
            let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
            let leaf = leaf_of(&dir, data.path(), 0);
            fs::write(leaf.join("cgroup.procs"), "").unwrap();
            let settled = driver.settle(started.pid, class);
            assert_eq!(
                settled.leaf,
                if left {
                    LeafEnd::Left
                } else {
                    LeafEnd::Emptied
                }
            );
            let drift = settled
                .breach
                .map(|breach| breach.drift)
                .unwrap_or_default();
            assert_eq!(drift.contains(&Drift::LeftLeaf), left, "{place}: {drift:?}");
        }
    }

    #[test]
    fn a_child_in_a_cgroup_below_its_own_leaf_has_not_left_it() {
        let name = "ark-0123456789ab-cdef01234567-child-0";
        let leaf = format!("/user.slice/x.scope/{name}");
        let leaf = leaf.as_str();
        assert!(in_leaf(leaf, leaf));
        assert!(in_leaf(&format!("{leaf}/"), leaf));
        assert!(in_leaf(&format!("{leaf}/inner"), leaf));
        assert!(in_leaf(&format!("{leaf}/inner/deeper"), leaf));
        assert!(!in_leaf("/user.slice/x.scope", leaf));
        assert!(!in_leaf(&format!("{leaf}1"), leaf));
        assert!(!in_leaf(&format!("{leaf}1/inner"), leaf));
        assert!(!in_leaf(
            "/user.slice/x.scope/ark-0123456789ab-supervisor",
            leaf
        ));
    }

    #[test]
    fn a_cgroup_named_like_the_leaf_elsewhere_reads_as_left() {
        let name = "ark-0123456789ab-cdef01234567-child-0";
        let leaf = format!("/user.slice/x.scope/{name}");
        // A child that makes a cgroup of its leaf's name under the supervisor leaf (or anywhere
        // else) and moves there has left: membership is the full path, never a name.
        for elsewhere in [
            format!("/user.slice/x.scope/ark-0123456789ab-supervisor/{name}"),
            format!("/user.slice/x.scope/ark-0123456789ab-supervisor/{name}/inner"),
            format!("/user.slice/{name}"),
            format!("/{name}"),
            format!("/other.slice/x.scope/{name}"),
        ] {
            assert!(
                !still_in(&elsewhere, "/user.slice/x.scope", name),
                "{elsewhere} read as in {leaf}"
            );
        }
    }

    #[test]
    fn the_enclosure_learns_its_own_path_from_where_its_self_move_landed() {
        let supervisor = "ark-0123456789ab-supervisor";
        assert_eq!(
            own_path_from(&format!("/user.slice/x.scope/{supervisor}"), supervisor),
            Some("/user.slice/x.scope".to_string())
        );
        assert_eq!(
            own_path_from(&format!("/user.slice/x.scope/{supervisor}/"), supervisor),
            Some("/user.slice/x.scope".to_string())
        );
        // Not in the supervisor leaf (a fixture, or the move did not land): no path is known.
        assert_eq!(own_path_from("/user.slice/x.scope", supervisor), None);
        assert_eq!(
            own_path_from(&format!("/user.slice/x.scope/{supervisor}x"), supervisor),
            None
        );
    }

    #[test]
    fn kill_and_stop_take_the_whole_tree_and_leftovers_are_killed_and_counted() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let mut enclosure = established(&dir, data.path());
        // A fixture lands nowhere real, so it states the path its leaves would have.
        enclosure.own = Some("/ark-fixture-own".to_string());
        let driver = BoundingDriver::with(enclosure, None, quiet_chain());
        let quota = ProcessQuota {
            pids_max: Some(16),
            ..ProcessQuota::default()
        };
        let marker = data.path().join("grandchild.pid");
        let mut tree = spec(Some(quota.clone()));
        tree.argv = vec![
            "{artifact}".into(),
            "-c".into(),
            format!("sleep 30 & echo $! > {}; wait", marker.display()),
        ];

        // Stop: the first signal goes to the process group, so the grandchild gets it too.
        let started = driver.start(&tree, &berth(data.path())).unwrap();
        let grandchild = wait_for_pid(&marker);
        driver.signal(started.pid, libc::SIGTERM).unwrap();
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        assert!(
            matches!(class, ExitClass::Signaled { signal: 15, .. }),
            "{class:?}"
        );
        assert!(
            gone_within(grandchild, Duration::from_secs(10)),
            "the grandchild outlived the stop"
        );
        let leaf = leaf_of(&dir, data.path(), 0);
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        driver.settle(started.pid, class);

        // Kill: written to the leaf's cgroup.kill AND sent to the child itself. The fixture leaf
        // holds no real process, which is exactly a child that left its leaf: the kill must still
        // reach it.
        fs::remove_file(&marker).unwrap();
        let started = driver.start(&tree, &berth(data.path())).unwrap();
        let grandchild = wait_for_pid(&marker);
        let leaf = leaf_of(&dir, data.path(), 1);
        fs::write(leaf.join("cgroup.events"), "populated 1\nfrozen 0\n").unwrap();
        driver.signal(started.pid, libc::SIGKILL).unwrap();
        assert_eq!(fs::read_to_string(leaf.join("cgroup.kill")).unwrap(), "1");
        let dead = gone_within(started.pid as i32, Duration::from_secs(10));
        // SAFETY: plain integers; the test's own children. Never leave them running.
        unsafe {
            libc::killpg(started.pid as libc::pid_t, libc::SIGKILL);
            libc::kill(started.pid as libc::pid_t, libc::SIGKILL);
        }
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        assert!(
            dead,
            "a kill that reached only the leaf left the child running"
        );
        assert_eq!(
            class,
            ExitClass::Signaled {
                signal: 9,
                core_dumped: false
            }
        );
        assert!(gone_within(grandchild, Duration::from_secs(10)));
        let settled = driver.settle(started.pid, class);
        assert_eq!(
            settled
                .breach
                .as_ref()
                .and_then(|breach| breach.killed.clone()),
            None,
            "ark's own kill is no quota kill"
        );
        assert_eq!(
            settled.breach.map(|breach| breach.drift),
            Some(vec![Drift::LeftLeaf]),
            "the fixture leaf never held the real child, and the signal saw so"
        );

        // Leftovers: the child exited, two processes still in its leaf are killed and counted.
        let started = driver
            .start(&spec(Some(quota)), &berth(data.path()))
            .unwrap();
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        let leaf = leaf_of(&dir, data.path(), 2);
        fs::write(leaf.join("cgroup.procs"), "5551\n5552\n").unwrap();
        let settled = driver.settle(started.pid, class);
        assert_eq!(settled.class, ExitClass::Exited { code: 0 });
        assert_eq!(settled.breach.unwrap().remained, 2);
        assert!(!leaf.exists());
    }

    #[test]
    fn work_left_in_sub_cgroups_of_the_leaf_is_killed_counted_and_removed_depth_first() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let quota = ProcessQuota {
            pids_max: Some(16),
            ..ProcessQuota::default()
        };
        let started = driver
            .start(&spec(Some(quota)), &berth(data.path()))
            .unwrap();
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        // The child (a nested ark, say) put its work into cgroups below its own leaf and exited
        // 0: the leaf holds no process itself, but its subtree is populated.
        let leaf = leaf_of(&dir, data.path(), 0);
        let fixture = DirFs::fixture(dir.path().to_path_buf());
        let name = leaf.file_name().unwrap().to_str().unwrap().to_string();
        let inner = Path::new(&name).join("inner");
        fixture.mkdir(&inner).unwrap();
        fixture.mkdir(&inner.join("deeper")).unwrap();
        fixture.mkdir(&Path::new(&name).join("empty")).unwrap();
        fs::write(dir.path().join(&inner).join("cgroup.procs"), "6661\n").unwrap();
        fs::write(
            dir.path().join(&inner).join("deeper/cgroup.procs"),
            "6662\n6663\n",
        )
        .unwrap();
        for populated in [leaf.clone(), dir.path().join(&inner)] {
            fs::write(populated.join("cgroup.events"), "populated 1\nfrozen 0\n").unwrap();
        }
        fs::write(
            dir.path().join(&inner).join("deeper/cgroup.events"),
            "populated 1\nfrozen 0\n",
        )
        .unwrap();
        // The child is gone from the leaf itself (the fixture holds the "0" its join wrote).
        fs::write(leaf.join("cgroup.procs"), "").unwrap();

        let settled = driver.settle(started.pid, class);
        assert_eq!(settled.class, ExitClass::Exited { code: 0 });
        assert_eq!(
            settled.breach.map(|breach| breach.remained),
            Some(3),
            "every process of the subtree is counted"
        );
        assert!(!leaf.exists(), "the leaf and its sub-cgroups are removed");
        let mut enclosure = lock(&driver.enclosure);
        assert_eq!(enclosure.release(), Ok(()));
    }

    #[test]
    fn a_kernel_without_memory_peak_is_named_once_at_establishment() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let enclosure = established(&dir, data.path());
        assert!(enclosure.enabled().contains("memory"));
        // The fixture's supervisor leaf has no memory.peak, as on a kernel before 5.19.
        assert!(enclosure.lacks_memory_peak());
        let supervisor = enclosure.supervisor.clone().unwrap();
        fs::write(dir.path().join(&supervisor).join("memory.peak"), "0\n").unwrap();
        assert!(!enclosure.lacks_memory_peak());
        drop(enclosure);
        // Not established: nothing is said about the kernel.
        let data = tempfile::tempdir().unwrap();
        let refused = Enclosure::sense(&quiet_chain(), &berth(data.path()), None);
        assert!(!refused.lacks_memory_peak());
    }

    #[test]
    fn a_peak_above_the_planned_bound_is_drift_even_when_the_knob_reads_as_written() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let quota = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            ..ProcessQuota::default()
        };
        let started = driver
            .start(&spec(Some(quota.clone())), &berth(data.path()))
            .unwrap();
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        // memory.max reads as written; the peak says the leaf held more than it while it ran.
        fs::write(leaf.join("memory.peak"), (33 * MIB).to_string()).unwrap();
        let settled = driver.settle(started.pid, class);
        let breach = settled.breach.expect("the excursion is witnessed");
        assert_eq!(breach.drift, vec![Drift::PeakOverBound]);
        assert_eq!(breach.memory_peak, Some(33 * MIB));

        // At the bound, and up to 8 pages past it (the kernel's own overshoot), is no drift and
        // no breach; one byte beyond that is drift.
        let page = driver.page_bytes;
        for (n, peak, drifted) in [
            (1, 32 * MIB, false),
            (2, 32 * MIB + 8 * page, false),
            (3, 32 * MIB + 8 * page + 1, true),
        ] {
            let started = driver
                .start(&spec(Some(quota.clone())), &berth(data.path()))
                .unwrap();
            let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
            let leaf = leaf_of(&dir, data.path(), n);
            fs::write(leaf.join("cgroup.procs"), "").unwrap();
            fs::write(leaf.join("memory.peak"), peak.to_string()).unwrap();
            let drift = driver
                .settle(started.pid, class)
                .breach
                .map(|breach| breach.drift);
            assert_eq!(
                drift,
                drifted.then(|| vec![Drift::PeakOverBound]),
                "peak {peak}"
            );
        }
    }

    #[test]
    fn a_reap_cannot_settle_the_next_owner_of_the_pid() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let start = || {
            driver
                .start(
                    &spec(Some(ProcessQuota {
                        pids_max: Some(16),
                        ..ProcessQuota::default()
                    })),
                    &berth(data.path()),
                )
                .unwrap()
                .pid
        };
        let first = start();
        let sibling = start();
        let (other_class, _) = crate::reaper::reap_with_rusage(sibling).unwrap();
        let old = leaf_of(&dir, data.path(), 0);
        let new = leaf_of(&dir, data.path(), 1);
        for path in [&old, &new] {
            fs::write(path.join("cgroup.procs"), "").unwrap();
        }
        driver
            .reap_using(first, |pid| {
                let result = crate::reaper::reap_with_rusage(pid)?;
                let mut map = lock(&driver.running);
                let replacement = map.remove(&sibling).unwrap();
                map.insert(pid, replacement);
                Ok(result)
            })
            .unwrap();
        assert!(!old.exists() && new.exists());
        driver.settle(first, other_class);
    }

    #[test]
    fn a_bound_that_drifts_while_the_child_runs_is_named_at_settle_by_kind() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let quota = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            pids_max: Some(16),
            ..ProcessQuota::default()
        };
        let started = driver
            .start(&spec(Some(quota.clone())), &berth(data.path()))
            .unwrap();
        assert!(started
            .enforcement
            .as_ref()
            .unwrap()
            .summary()
            .contains("in its own leaf (cooperative)"));
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        // Someone raised the ceiling while the child ran.
        fs::write(leaf.join("memory.max"), "max\n").unwrap();
        let settled = driver.settle(started.pid, class);
        let drift = settled.breach.expect("drift is witnessed").drift;
        assert_eq!(
            drift,
            vec![Drift::KnobChanged {
                knob: CgroupKnob::MemoryMax
            }]
        );
        let json = serde_json::to_string(&drift).unwrap();
        assert!(!json.contains("max\\n") && !json.contains(dir.path().to_str().unwrap()));

        // Nothing drifted: no breach at all.
        let started = driver
            .start(&spec(Some(quota)), &berth(data.path()))
            .unwrap();
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        fs::write(leaf_of(&dir, data.path(), 1).join("cgroup.procs"), "").unwrap();
        assert_eq!(driver.settle(started.pid, class).breach, None);
    }

    /// A start held in its launch (here, the child's pre-exec join write blocks on a full FIFO,
    /// so the spawn waits) does not hold the enclosure lock: a signal on another thread, which
    /// takes that lock, answers while the start is still held.
    #[test]
    fn a_start_held_in_its_launch_stalls_no_signal() {
        use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt};
        struct JoinBlocks(DirFs, PathBuf);
        impl CgroupFs for JoinBlocks {
            fn read(&self, rel: &Path) -> io::Result<String> {
                self.0.read(rel)
            }
            fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
                self.0.write(rel, value)
            }
            fn mkdir(&self, rel: &Path) -> io::Result<()> {
                self.0.mkdir(rel)
            }
            fn rmdir(&self, rel: &Path) -> io::Result<()> {
                self.0.rmdir(rel)
            }
            fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
                self.0.child_dirs(rel)
            }
            fn writable(&self, rel: &Path) -> bool {
                self.0.writable(rel)
            }
            fn open_for_join(&self, _rel: &Path) -> io::Result<OwnedFd> {
                // The FIFO opened read-write (so the open never waits) and filled: the child's
                // one-byte join write blocks until the test drains it.
                let path = std::ffi::CString::new(self.1.as_os_str().as_bytes()).unwrap();
                // SAFETY: a valid NUL-terminated path; the returned descriptor is owned below.
                let raw = unsafe {
                    libc::open(
                        path.as_ptr(),
                        libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC,
                    )
                };
                if raw < 0 {
                    return Err(io::Error::last_os_error());
                }
                // SAFETY: `raw` is a fresh descriptor this function alone holds.
                let fd = unsafe { OwnedFd::from_raw_fd(raw) };
                for size in [4096usize, 1] {
                    let chunk = vec![0u8; size];
                    // SAFETY: writes from a live buffer of `size` bytes to an owned descriptor.
                    while unsafe { libc::write(fd.as_raw_fd(), chunk.as_ptr().cast(), size) } > 0 {}
                }
                // SAFETY: plain flag calls on the owned descriptor; the child's write must block.
                unsafe {
                    let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
                    libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK);
                }
                Ok(fd)
            }
        }
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let fifo = data.path().join("join.fifo");
        let path = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: a valid NUL-terminated path in this test's own temporary directory.
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        let enclosure = Enclosure::establish(
            Box::new(JoinBlocks(
                DirFs::fixture(dir.path().to_path_buf()),
                fifo.clone(),
            )),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
        );
        assert_eq!(enclosure.not_delegated(), None);
        let driver = Arc::new(BoundingDriver::with(enclosure, None, quiet_chain()));
        let starter = {
            let driver = Arc::clone(&driver);
            let berth = berth(data.path());
            thread::spawn(move || {
                driver.start(
                    &spec(Some(ProcessQuota {
                        pids_max: Some(16),
                        ..ProcessQuota::default()
                    })),
                    &berth,
                )
            })
        };
        // The start has made its leaf: it is at, or about to reach, its launch.
        let deadline = Instant::now() + Duration::from_secs(10);
        while leaves(&dir, data.path()).is_empty() {
            assert!(Instant::now() < deadline, "the start never made its leaf");
            thread::sleep(Duration::from_millis(20));
        }
        thread::sleep(Duration::from_millis(200));
        let (answered_tx, answered) = std::sync::mpsc::channel();
        {
            let driver = Arc::clone(&driver);
            // `not_delegated` takes the enclosure lock by contract and does nothing else, so it
            // answers in time only if the held start is not holding that lock.
            thread::spawn(move || {
                let _ = driver.not_delegated();
                let _ = answered_tx.send(());
            });
        }
        let in_time = answered.recv_timeout(Duration::from_secs(10)).is_ok();
        // Drain the FIFO so the held start finishes, whatever the answer was.
        let mut reader = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&fifo)
            .unwrap();
        let mut sink = vec![0u8; 1 << 17];
        let _ = io::Read::read(&mut reader, &mut sink);
        let started = starter.join().unwrap().unwrap();
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        driver.settle(started.pid, class);
        assert!(
            in_time,
            "a call that takes the enclosure lock waited on a start held in its launch"
        );
    }

    #[test]
    fn a_stop_reaches_a_child_that_left_its_own_process_group() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let marker = data.path().join("moved.pid");
        // SAFETY: getpgrp takes nothing and cannot fail.
        let ours = unsafe { libc::getpgrp() };
        let mut child = spec(Some(ProcessQuota {
            pids_max: Some(16),
            ..ProcessQuota::default()
        }));
        // A grandchild keeps the child's own group alive; the child then becomes this test
        // binary (the helper below), which joins this test's group.
        let me = std::env::current_exe().unwrap();
        child.argv = vec![
            "{artifact}".into(),
            "-c".into(),
            format!(
                "sleep 30 & export {PGID_VAR}={ours} {MARKER_VAR}='{m}'; \
                 exec '{me}' --exact enforce::tests::{HELPER} --nocapture --test-threads=1",
                m = marker.display(),
                me = me.display(),
            ),
        ];
        let started = driver.start(&child, &berth(data.path())).unwrap();
        assert_eq!(wait_for_pid(&marker) as u32, started.pid);
        driver.signal(started.pid, libc::SIGTERM).unwrap();
        let dead = gone_within(started.pid as i32, Duration::from_secs(10));
        // SAFETY: plain integers; the test's own children. Never leave them running.
        unsafe {
            libc::killpg(started.pid as libc::pid_t, libc::SIGKILL);
            libc::kill(started.pid as libc::pid_t, libc::SIGKILL);
        }
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        assert!(
            dead,
            "the stop reached the group the child left, not the child"
        );
        assert!(
            matches!(class, ExitClass::Signaled { signal: 15, .. }),
            "{class:?}"
        );
        fs::write(leaf_of(&dir, data.path(), 0).join("cgroup.procs"), "").unwrap();
        driver.settle(started.pid, class);
    }

    /// BD8: starts a bounded child whose helper leaves the child's process group (a new
    /// session) and holds on; returns the driver, the child's pid, the helper's pid and the leaf.
    /// The helper is listed in the fixture leaf, as the kernel lists a forked process, and pid 1
    /// beside it: a process ark did not start and never reaps.
    fn a_child_with_a_helper_in_its_own_session(
        dir: &tempfile::TempDir,
        data: &Path,
    ) -> (BoundingDriver, u32, libc::pid_t, PathBuf) {
        crate::reaper::become_subreaper().unwrap();
        let driver = BoundingDriver::with(established(dir, data), None, quiet_chain());
        let marker = data.join("helper.pid");
        let mut child = spec(Some(ProcessQuota {
            pids_max: Some(16),
            ..ProcessQuota::default()
        }));
        child.argv = vec![
            "{artifact}".into(),
            "-c".into(),
            format!(
                "setsid sleep 30 & echo $! > '{m}.partial' && mv '{m}.partial' '{m}'; exec sleep 30",
                m = marker.display(),
            ),
        ];
        let started = driver.start(&child, &berth(data)).unwrap();
        let helper = wait_for_pid(&marker);
        let leaf = leaf_of(dir, data, 0);
        fs::write(
            leaf.join("cgroup.procs"),
            format!("{}\n{helper}\n1\n", started.pid),
        )
        .unwrap();
        (driver, started.pid, helper, leaf)
    }

    fn zombie_or_alive(pid: libc::pid_t) -> bool {
        // SAFETY: signal 0 only checks existence; a zombie still exists.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    /// BD8: when ark kills a leaf, the processes it read from the leaf before the kill and that
    /// became its children are reaped by their own pids; nothing it did not start is waited on
    /// or named, and no zombie child of ark remains.
    #[test]
    fn a_killed_leaf_leaves_no_zombie_of_its_helper() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let (driver, pid, helper, _leaf) =
            a_child_with_a_helper_in_its_own_session(&dir, data.path());
        crate::driver::keep_said();
        driver.signal(pid, libc::SIGKILL).unwrap();
        // The fixture's `cgroup.kill` only empties the file; the kernel's would kill the helper
        // too, which left the child's group and session and so outlives the group kill.
        // SAFETY: plain integers; this test's own grandchild.
        unsafe { libc::kill(helper, libc::SIGKILL) };
        let (class, _) = crate::reaper::reap_with_rusage(pid).unwrap();
        // The helper is now this process's (the subreaper's) child: a zombie until reaped.
        driver.settle(pid, class);
        let left = zombie_or_alive(helper);
        if left {
            // SAFETY: the test's own child, by pid; never left behind.
            unsafe { libc::waitpid(helper, std::ptr::null_mut(), 0) };
        }
        assert!(
            !left,
            "the helper killed with the leaf is left a zombie of ark"
        );
        let said = crate::driver::said();
        assert!(
            !said
                .iter()
                .any(|line| line.contains("pid 1 ") || line.contains("pid 1,")),
            "a process ark did not start is skipped without a line: {said:?}"
        );
    }

    /// BD8: a process read from the leaf that does not die within the settle bound is named in a
    /// line and left running; it is never waited on past the bound.
    #[test]
    fn a_helper_that_outlives_the_bound_is_named_and_left() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let (driver, pid, helper, _leaf) =
            a_child_with_a_helper_in_its_own_session(&dir, data.path());
        crate::driver::keep_said();
        driver.signal(pid, libc::SIGKILL).unwrap();
        let (class, _) = crate::reaper::reap_with_rusage(pid).unwrap();
        let begun = Instant::now();
        driver.settle(pid, class);
        let waited = begun.elapsed();
        let alive = zombie_or_alive(helper);
        // SAFETY: the test's own child, by pid; never left behind.
        unsafe {
            libc::kill(helper, libc::SIGKILL);
            libc::waitpid(helper, std::ptr::null_mut(), 0);
        }
        assert!(alive, "the helper outlived the kill and is left running");
        assert!(waited < LEAF_DRAIN + Duration::from_secs(3), "{waited:?}");
        let said = crate::driver::said();
        assert!(
            said.iter()
                .any(|line| line.contains(&format!("pid {helper}")) && line.contains("left")),
            "{said:?}"
        );
    }

    const PGID_VAR: &str = "ARK_TEST_JOIN_PGID";
    const MARKER_VAR: &str = "ARK_TEST_MARKER";
    const HELPER: &str = "helper_joins_a_process_group_and_waits";

    /// Not a check of its own: the process `a_stop_reaches_a_child_that_left_its_own_process_group`
    /// re-executes this test binary into. With [`PGID_VAR`] set it joins that process group,
    /// writes its pid to [`MARKER_VAR`] and sleeps; in any other run it returns at once.
    #[test]
    fn helper_joins_a_process_group_and_waits() {
        let (Ok(pgid), Ok(marker)) = (std::env::var(PGID_VAR), std::env::var(MARKER_VAR)) else {
            return;
        };
        let pgid: libc::pid_t = pgid.parse().unwrap();
        // SAFETY: plain integers; moves this helper process into the named group.
        assert_eq!(unsafe { libc::setpgid(0, pgid) }, 0);
        // Written whole, then renamed: the reader never sees part of the pid.
        let partial = format!("{marker}.partial");
        fs::write(&partial, std::process::id().to_string()).unwrap();
        fs::rename(&partial, &marker).unwrap();
        thread::sleep(Duration::from_secs(30));
    }

    fn wait_for_pid(marker: &Path) -> i32 {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(pid) = fs::read_to_string(marker)
                .ok()
                .and_then(|text| text.trim().parse().ok())
            {
                return pid;
            }
            assert!(
                Instant::now() < deadline,
                "the child never wrote its grandchild's pid"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn gone_within(pid: i32, patience: Duration) -> bool {
        let deadline = Instant::now() + patience;
        loop {
            // SAFETY: signal 0 only checks existence. A zombie still exists: the grandchild is
            // reparented to init (or a subreaper), which reaps it.
            if unsafe { libc::kill(pid, 0) } != 0 {
                return true;
            }
            let state = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            if state
                .rsplit(") ")
                .next()
                .is_some_and(|rest| rest.starts_with('Z'))
            {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn every_declared_knob_is_written_in_order_and_read_back_in_the_leaf() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let quota = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            pids_max: Some(16),
            cpu_share_millis: Some(500),
            ..ProcessQuota::default()
        };
        let started = driver
            .start(&spec(Some(quota)), &berth(data.path()))
            .unwrap();
        let enforcement = started.enforcement.clone().unwrap();
        assert_eq!(enforcement.tier, EffectiveTier::Enforced, "{enforcement:?}");
        assert!(enforcement.leaf);
        let leaf = leaf_of(&dir, data.path(), 0);
        let read = |file: &str| fs::read_to_string(leaf.join(file)).unwrap();
        assert_eq!(read("memory.max"), (32 * MIB).to_string());
        assert_eq!(read("memory.high"), (31 * MIB).to_string());
        assert_eq!(read("memory.swap.max"), "0");
        assert_eq!(read("memory.oom.group"), "1");
        assert_eq!(read("pids.max"), "16");
        assert_eq!(read("cpu.weight"), "50");
        let share = enforcement
            .resources
            .iter()
            .find(|r| r.resource == BoundResource::CpuShare)
            .unwrap();
        assert_eq!(
            share.cpu_weight,
            Some(50),
            "the record states the weight written"
        );
        assert_eq!(
            read("cpu.max"),
            "max 100000\n",
            "no hard figure, nothing written"
        );
        // The pre-exec join wrote "0" to the leaf's procs file before the program ran.
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        assert_eq!(read("cgroup.procs"), "0");
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        let settled = driver.settle(started.pid, class);
        assert_eq!(settled.class, ExitClass::Exited { code: 0 });
        assert_eq!(settled.breach, None);
        assert!(!leaf.exists(), "the leaf is removed after its child");
    }

    /// A fixture whose `memory.swap.max` refuses every write (not absent: refused).
    struct SwapRefused(DirFs);
    impl CgroupFs for SwapRefused {
        fn read(&self, rel: &Path) -> io::Result<String> {
            self.0.read(rel)
        }
        fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
            if rel.ends_with("memory.swap.max") {
                return Err(io::Error::from_raw_os_error(libc::EACCES));
            }
            self.0.write(rel, value)
        }
        fn mkdir(&self, rel: &Path) -> io::Result<()> {
            self.0.mkdir(rel)
        }
        fn rmdir(&self, rel: &Path) -> io::Result<()> {
            self.0.rmdir(rel)
        }
        fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
            self.0.child_dirs(rel)
        }
        fn writable(&self, rel: &Path) -> bool {
            self.0.writable(rel)
        }
        fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
            self.0.open_for_join(rel)
        }
    }

    #[test]
    fn a_kill_by_the_leafs_own_ceiling_is_witnessed_at_the_lower_tier_and_never_when_ark_killed() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let enclosure = Enclosure::establish(
            Box::new(SwapRefused(DirFs::fixture(dir.path().to_path_buf()))),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
        );
        let driver =
            BoundingDriver::with(enclosure, None, quiet_chain()).with_swap_total(Some(MIB));
        let quota = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            ..ProcessQuota::default()
        };
        let sigkill = ExitClass::Signaled {
            signal: 9,
            core_dumped: false,
        };
        // The leaf's own limit fired: its local out-of-memory count moved with the kill.
        let fire = |leaf: &Path| {
            fs::write(
                leaf.join("memory.events"),
                "low 0\nhigh 3\nmax 9\noom 1\noom_kill 1\noom_group_kill 1\n",
            )
            .unwrap();
            fs::write(
                leaf.join("memory.events.local"),
                "low 0\nhigh 3\nmax 9\noom 1\noom_kill 1\noom_group_kill 1\n",
            )
            .unwrap();
            // The leaf reached its bound: the peak is the evidence.
            fs::write(leaf.join("memory.peak"), (32 * MIB).to_string()).unwrap();
            fs::write(leaf.join("cgroup.procs"), "").unwrap();
        };

        let started = driver
            .start(&spec(Some(quota.clone())), &berth(data.path()))
            .unwrap();
        let enforcement = started.enforcement.clone().unwrap();
        assert_eq!(enforcement.tier, EffectiveTier::Bounded, "{enforcement:?}");
        assert_eq!(
            enforcement.resources[0].leaf_refused,
            Some(NoLeaf::KnobRefused {
                knob: CgroupKnob::MemorySwapMax
            })
        );
        let leaf = leaf_of(&dir, data.path(), 0);
        assert_eq!(
            fs::read_to_string(leaf.join("memory.max")).unwrap(),
            (32 * MIB).to_string()
        );
        let _ = crate::reaper::reap_with_rusage(started.pid);
        fire(&leaf);
        let settled = driver.settle(started.pid, sigkill);
        assert_eq!(settled.class, ExitClass::OomKilled);
        let breach = settled.breach.unwrap();
        assert_eq!(
            breach.killed,
            Some(ark_core::enforce::QuotaKill {
                resource: BoundResource::Memory,
                limit: 32 * MIB,
                tier: EffectiveTier::Bounded,
                scope: ark_core::enforce::KillScope::Leaf,
            })
        );
        assert_eq!(breach.high_events, 3);

        // ark sent the SIGKILL itself: the same counters are never the bound's kill.
        let started = driver
            .start(&spec(Some(quota)), &berth(data.path()))
            .unwrap();
        let _ = driver.signal(started.pid, libc::SIGKILL);
        let _ = crate::reaper::reap_with_rusage(started.pid);
        let leaf = leaf_of(&dir, data.path(), 1);
        fire(&leaf);
        let settled = driver.settle(started.pid, sigkill);
        assert_eq!(settled.class, sigkill);
        assert_eq!(settled.breach.unwrap().killed, None);
    }

    #[test]
    fn a_knob_that_reads_back_wrong_falls_back_and_the_tier_says_so() {
        struct Mangling(DirFs);
        impl CgroupFs for Mangling {
            fn read(&self, rel: &Path) -> io::Result<String> {
                if rel.ends_with("pids.max") {
                    return Ok("max\n".into());
                }
                self.0.read(rel)
            }
            fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
                self.0.write(rel, value)
            }
            fn mkdir(&self, rel: &Path) -> io::Result<()> {
                self.0.mkdir(rel)
            }
            fn rmdir(&self, rel: &Path) -> io::Result<()> {
                self.0.rmdir(rel)
            }
            fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
                self.0.child_dirs(rel)
            }
            fn writable(&self, rel: &Path) -> bool {
                self.0.writable(rel)
            }
            fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
                self.0.open_for_join(rel)
            }
        }
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let enclosure = Enclosure::establish(
            Box::new(Mangling(DirFs::fixture(dir.path().to_path_buf()))),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
        );
        let driver = BoundingDriver::with(enclosure, None, quiet_chain());
        let quota = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            pids_max: Some(16),
            ..ProcessQuota::default()
        };
        let started = driver
            .start(&spec(Some(quota)), &berth(data.path()))
            .unwrap();
        let enforcement = started.enforcement.unwrap();
        // Memory held in the leaf; pids read back wrong and no per-child rlimit exists for it.
        assert_eq!(enforcement.tier, EffectiveTier::None);
        let pids = enforcement
            .resources
            .iter()
            .find(|r| r.resource == BoundResource::Pids)
            .unwrap();
        assert_eq!(
            pids.leaf_refused,
            Some(NoLeaf::KnobRefused {
                knob: CgroupKnob::PidsMax
            })
        );
        assert_eq!(
            pids.applied,
            Applied::NotApplied {
                why: NotApplied::ProcessRlimitIsPerUser
            }
        );
        let memory = &enforcement.resources[0];
        assert_eq!(memory.applied, Applied::Leaf);
    }

    /// Without a leaf a kill still takes the child's whole process group: a descendant that
    /// ignores SIGTERM (so no earlier stop could have reached it) dies with the child.
    #[test]
    fn without_a_leaf_a_kill_reaches_the_group_then_the_child() {
        let dir = own(&format!("{}\n9999\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let quota = ProcessQuota {
            memory_max_bytes: Some(256 * MIB),
            ..ProcessQuota::default()
        };
        let marker = data.path().join("descendant.pid");
        let mut tree = spec(Some(quota));
        tree.argv = vec![
            "{artifact}".into(),
            "-c".into(),
            format!(
                "(trap '' TERM; exec sleep 30) & echo $! > {}; wait",
                marker.display()
            ),
        ];
        let started = driver.start(&tree, &berth(data.path())).unwrap();
        let enforcement = started.enforcement.clone().unwrap();
        assert_eq!(enforcement.no_leaf, Some(NoLeaf::Shared), "{enforcement:?}");
        let descendant = wait_for_pid(&marker);
        driver.signal(started.pid, libc::SIGKILL).unwrap();
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        let reached = gone_within(descendant, Duration::from_secs(10));
        // SAFETY: plain integers; the test's own descendant. Never leave it running.
        unsafe { libc::kill(descendant, libc::SIGKILL) };
        assert!(
            matches!(class, ExitClass::Signaled { signal: 9, .. }),
            "{class:?}"
        );
        assert!(
            reached,
            "a kill without a leaf left the child's group running"
        );
    }

    #[test]
    fn without_a_leaf_a_required_tier_refuses_and_nothing_starts() {
        let dir = own(&format!("{}\n9999\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let quota = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            require_tier: Some(EffectiveTier::Enforced),
            ..ProcessQuota::default()
        };
        let Err(DriverError::TierRefused(enforcement)) =
            driver.start(&spec(Some(quota)), &berth(data.path()))
        else {
            panic!("a child requiring Enforced started below it");
        };
        assert_eq!(enforcement.tier, EffectiveTier::Bounded);
        assert_eq!(enforcement.refused_below, Some(EffectiveTier::Enforced));
        assert_eq!(enforcement.no_leaf, Some(NoLeaf::Shared));
        assert_eq!(
            fs::read_dir(dir.path())
                .unwrap()
                .filter(|e| e.as_ref().unwrap().path().is_dir())
                .count(),
            0
        );
    }

    #[test]
    fn a_required_tier_refuses_on_every_driver_before_anything_runs() {
        let data = tempfile::tempdir().unwrap();
        let marker = data.path().join("ran");
        let mut child = spec(Some(ProcessQuota {
            require_tier: Some(EffectiveTier::Bounded),
            ..ProcessQuota::default()
        }));
        child.argv = vec![
            "{artifact}".into(),
            "-c".into(),
            format!("touch {}", marker.display()),
        ];
        let bounded = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            require_tier: Some(EffectiveTier::Bounded),
            ..ProcessQuota::default()
        };
        let mut with_figure = child.clone();
        with_figure.quota = Some(bounded);
        let dir = own(&format!("{}\n", std::process::id()));
        let bounding = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let unbounded_driver = crate::unbounded::UnboundedDriver::sense(&Berth::default(), None);
        let cases: [(&dyn Driver, &ChildSpec); 4] = [
            (&NativeDriver, &with_figure),
            (&unbounded_driver, &with_figure),
            // No figure: invalid in a manifest, and refused here before the early return.
            (&bounding, &child),
            (&NativeDriver, &child),
        ];
        for (driver, spec) in cases {
            let Err(DriverError::TierRefused(enforcement)) =
                driver.start(spec, &berth(data.path()))
            else {
                panic!("a child requiring Bounded started on a driver that cannot reach it");
            };
            assert_eq!(enforcement.tier, EffectiveTier::None);
            assert_eq!(enforcement.refused_below, Some(EffectiveTier::Bounded));
        }
        thread::sleep(Duration::from_millis(200));
        assert!(!marker.exists(), "a refused child ran");
    }

    #[test]
    fn without_a_leaf_an_outer_enforcer_is_named_and_the_tier_is_delegated() {
        let dir = own(&format!("{}\n9999\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let mut chain = quiet_chain();
        chain.boundaries.push(Boundary {
            kind: BoundaryKind::ClusterWorkload,
            enforcer: Enforcer::ClusterAgent,
            source: PathBuf::from("/fixture"),
            writable: Some(false),
            memory_max: Reading::NoLimit,
            memory_high: Reading::NoLimit,
            cpu_quota_millis: Reading::NoLimit,
            cpuset_cpus: Reading::NoLimit,
            pids_max: Reading::Limit(512),
        });
        chain.governing.pids = Some(Governed {
            value: 512,
            at: Level::Boundary(0),
            enforcer: Enforcer::ClusterAgent,
            knob: Knob::PidsMax,
            incomplete: false,
            unseen: Unseen::default(),
        });
        let driver = BoundingDriver::with(established(&dir, data.path()), None, chain);
        let quota = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            pids_max: Some(16),
            ..ProcessQuota::default()
        };
        let started = driver
            .start(&spec(Some(quota)), &berth(data.path()))
            .unwrap();
        let enforcement = started.enforcement.unwrap();
        assert_eq!(enforcement.tier, EffectiveTier::Delegated);
        assert_eq!(
            enforcement.resources[1].applied,
            Applied::Outer {
                enforcer: OuterEnforcer::ClusterAgent
            }
        );
        assert_eq!(enforcement.resources[0].applied, Applied::Rlimit);
    }

    #[test]
    fn a_niced_ark_still_starts_a_share_bounded_child_and_says_the_nice_was_inherited() {
        let dir = own(&format!("{}\n9999\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let quota = ProcessQuota {
            cpu_share_millis: Some(500),
            ..ProcessQuota::default()
        };
        let berth = berth(data.path());
        let child = spec(Some(quota));
        // Nice is per thread on Linux: only this scoped thread is niced, never the test process.
        let (started, nice) = thread::scope(|scope| {
            scope
                .spawn(|| {
                    // Never below what the thread already has: raising priority needs privilege.
                    let target = inherited_nice().unwrap().max(10);
                    // SAFETY: plain integers; lowering this thread's own priority needs no privilege.
                    assert_eq!(
                        unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, target) },
                        0
                    );
                    let started = driver.start(&child, &berth);
                    // Reap on this thread: the parent-death signal follows the thread that
                    // forked, so the child must not outlive it.
                    let class = started
                        .as_ref()
                        .ok()
                        .map(|started| crate::reaper::reap_with_rusage(started.pid).unwrap().0);
                    (
                        started.map(|started| (started, class)),
                        (inherited_nice().unwrap(), target),
                    )
                })
                .join()
                .unwrap()
        });
        assert_eq!(nice.0, nice.1);
        let (started, class) =
            started.expect("a niced ark refused or failed a share-bounded child");
        let enforcement = started.enforcement.clone().unwrap();
        assert_eq!(enforcement.tier, EffectiveTier::Bounded);
        assert_eq!(
            enforcement.resources[0].applied,
            Applied::Inherited { value: nice.1 }
        );
        assert_eq!(class, Some(ExitClass::Exited { code: 0 }));
        assert!(enforcement.summary().contains("(a share, not a ceiling)"));
    }

    #[test]
    fn an_absent_swap_knob_holds_only_on_a_machine_without_swap() {
        struct NoSwapKnob(DirFs);
        impl CgroupFs for NoSwapKnob {
            fn read(&self, rel: &Path) -> io::Result<String> {
                self.0.read(rel)
            }
            fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
                if rel.ends_with("memory.swap.max") {
                    return Err(io::Error::from_raw_os_error(libc::ENOENT));
                }
                self.0.write(rel, value)
            }
            fn mkdir(&self, rel: &Path) -> io::Result<()> {
                self.0.mkdir(rel)
            }
            fn rmdir(&self, rel: &Path) -> io::Result<()> {
                self.0.rmdir(rel)
            }
            fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
                self.0.child_dirs(rel)
            }
            fn writable(&self, rel: &Path) -> bool {
                self.0.writable(rel)
            }
            fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
                self.0.open_for_join(rel)
            }
        }
        let quota = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            ..ProcessQuota::default()
        };
        for (swap, tier) in [
            (Some(0), EffectiveTier::Enforced),
            (Some(MIB), EffectiveTier::Bounded),
            (None, EffectiveTier::Bounded),
        ] {
            let dir = own(&format!("{}\n", std::process::id()));
            let data = tempfile::tempdir().unwrap();
            let enclosure = Enclosure::establish(
                Box::new(NoSwapKnob(DirFs::fixture(dir.path().to_path_buf()))),
                std::process::id(),
                &berth(data.path()),
                berth_lock(data.path()),
            );
            let driver = BoundingDriver::with(enclosure, None, quiet_chain()).with_swap_total(swap);
            let started = driver
                .start(&spec(Some(quota.clone())), &berth(data.path()))
                .unwrap();
            let enforcement = started.enforcement.clone().unwrap();
            assert_eq!(enforcement.tier, tier, "swap {swap:?}: {enforcement:?}");
            let memory = &enforcement.resources[0];
            if swap == Some(0) {
                assert_eq!(memory.notes, vec![KnobNote::SwapKnobAbsentNoSwap]);
            } else {
                assert_eq!(
                    memory.leaf_refused,
                    Some(NoLeaf::KnobRefused {
                        knob: CgroupKnob::MemorySwapMax
                    })
                );
            }
            let _ = crate::reaper::reap_with_rusage(started.pid);
        }
    }

    #[test]
    fn memory_below_one_page_is_refused_and_nothing_is_made() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let quota = ProcessQuota {
            memory_max_bytes: Some(10),
            ..ProcessQuota::default()
        };
        let Err(DriverError::Unexpressible(why)) =
            driver.start(&spec(Some(quota)), &berth(data.path()))
        else {
            panic!("a figure below one page was raised or started");
        };
        assert!(why.contains("one page"), "{why}");
        assert!(leaves(&dir, data.path()).is_empty());
    }

    #[test]
    fn a_child_that_declares_nothing_starts_as_before() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let started = driver.start(&spec(None), &berth(data.path())).unwrap();
        assert_eq!(started.enforcement, None);
        assert!(leaves(&dir, data.path()).is_empty());
    }

    #[test]
    fn a_process_at_a_cgroup_namespace_root_has_its_own_reason() {
        let data = tempfile::tempdir().unwrap();
        let mut chain = quiet_chain();
        chain.cgroup = CgroupState::Unified {
            leaf: "/".into(),
            v1_held: BTreeSet::new(),
            ancestors_hidden: true,
        };
        let enclosure = Enclosure::sense(&chain, &berth(data.path()), None);
        assert_eq!(enclosure.not_delegated(), Some(NoLeaf::AtNamespaceRoot));
        chain.cgroup = CgroupState::V1Only;
        let enclosure = Enclosure::sense(&chain, &berth(data.path()), None);
        assert_eq!(enclosure.not_delegated(), Some(NoLeaf::NoCgroupV2));
    }

    #[test]
    fn leaf_names_carry_the_berth_and_a_safe_child_name() {
        assert_eq!(leaf_component("conductor/../x y"), "conductor____x_y");
        let a = leaf_prefix(&berth(Path::new("/a")));
        let b = leaf_prefix(&berth(Path::new("/b")));
        assert_ne!(a, b);
        assert_eq!(a.len(), "ark-".len() + 12 + 1);
        let _ = OuterEnforcer::ServiceManager;
        let _: RuntimeEnvelope = RuntimeEnvelope::default();
    }

    /// A fixture whose `memory.max` refuses writes once `locked` is set: a knob ark set at start
    /// that it cannot put back later.
    struct MaxLocks(DirFs, Arc<std::sync::atomic::AtomicBool>);
    impl CgroupFs for MaxLocks {
        fn read(&self, rel: &Path) -> io::Result<String> {
            self.0.read(rel)
        }
        fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
            if rel.ends_with("memory.max") && self.1.load(Ordering::SeqCst) {
                return Err(io::Error::from_raw_os_error(libc::EACCES));
            }
            self.0.write(rel, value)
        }
        fn mkdir(&self, rel: &Path) -> io::Result<()> {
            self.0.mkdir(rel)
        }
        fn rmdir(&self, rel: &Path) -> io::Result<()> {
            self.0.rmdir(rel)
        }
        fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
            self.0.child_dirs(rel)
        }
        fn writable(&self, rel: &Path) -> bool {
            self.0.writable(rel)
        }
        fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
            self.0.open_for_join(rel)
        }
    }

    fn locking_driver(
        dir: &tempfile::TempDir,
        data: &Path,
    ) -> (BoundingDriver, Arc<std::sync::atomic::AtomicBool>) {
        let locked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let enclosure = Enclosure::establish(
            Box::new(MaxLocks(
                DirFs::fixture(dir.path().to_path_buf()),
                Arc::clone(&locked),
            )),
            std::process::id(),
            &berth(data),
            berth_lock(data),
        );
        let driver = BoundingDriver::with(enclosure, None, quiet_chain()).with_swap_total(None);
        (driver, locked)
    }

    fn memory_and_pids() -> ProcessQuota {
        ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            pids_max: Some(16),
            ..ProcessQuota::default()
        }
    }

    #[test]
    fn the_watch_tick_reapplies_a_raised_memory_max_and_the_tier_stays_enforced() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let started = driver
            .start(&spec(Some(memory_and_pids())), &berth(data.path()))
            .unwrap();
        let tier = started.enforcement.as_ref().unwrap().tier.clone();
        let leaf = leaf_of(&dir, data.path(), 0);
        // Nothing changed: the look says nothing.
        assert_eq!(driver.recheck(started.pid), None);
        // Someone raised the ceiling while the child ran: the next look puts it back, and the
        // tier stays.
        fs::write(leaf.join("memory.max"), "max\n").unwrap();
        assert_eq!(driver.recheck(started.pid), None, "put back, not lowered");
        assert_eq!(
            fs::read_to_string(leaf.join("memory.max")).unwrap(),
            (32 * MIB).to_string()
        );
        fs::write(leaf.join("memory.max"), "max\n").unwrap();
        assert_eq!(driver.recheck(started.pid), None);
        assert_eq!(
            fs::read_to_string(leaf.join("memory.max")).unwrap(),
            (32 * MIB).to_string()
        );
        // The witness still says it happened, though the knob reads as written at settle.
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        let settled = driver.settle(started.pid, class);
        assert_eq!(
            settled.breach.expect("the drift is witnessed").drift,
            vec![Drift::KnobChanged {
                knob: CgroupKnob::MemoryMax
            }]
        );
        assert_eq!(tier, EffectiveTier::Enforced);
    }

    /// BD4: one look where memory's put-back is refused and pids reaches its fifth contested
    /// put-back. Each lowered resource carries the reason that lowered it; the recheck's one
    /// reason (the withdrawal's) is the one whose loss took the tier below the requirement,
    /// memory's here (the record lists memory first). BD7: one line says the lowering.
    #[test]
    fn a_mixed_look_lowers_each_resource_for_its_own_reason() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let (driver, locked) = locking_driver(&dir, data.path());
        let quota = ProcessQuota {
            require_tier: Some(EffectiveTier::Enforced),
            ..memory_and_pids()
        };
        let started = driver
            .start(&spec(Some(quota)), &berth(data.path()))
            .unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        for _ in 0..(ark_core::drift::CONTESTED_TICKS - 1) {
            fs::write(leaf.join("pids.max"), "max\n").unwrap();
            assert_eq!(driver.recheck(started.pid), None);
        }
        locked.store(true, Ordering::SeqCst);
        fs::write(leaf.join("memory.max"), "max\n").unwrap();
        fs::write(leaf.join("pids.max"), "max\n").unwrap();
        let lowered = driver.recheck(started.pid).expect("the look lowers");
        let refused = NoLeaf::KnobRefused {
            knob: CgroupKnob::MemoryMax,
        };
        let contested = NoLeaf::KnobContested {
            knob: CgroupKnob::PidsMax,
        };
        let of = |resource: BoundResource| {
            lowered
                .enforcement
                .resources
                .iter()
                .find(|entry| entry.resource == resource)
                .cloned()
                .unwrap()
        };
        let memory = of(BoundResource::Memory);
        assert_eq!(memory.leaf_refused, Some(refused));
        assert_eq!(
            memory.applied,
            Applied::NotApplied {
                why: NotApplied::LostWhileRunning
            }
        );
        let pids = of(BoundResource::Pids);
        assert_eq!(
            pids.leaf_refused,
            Some(contested),
            "pids carries its own reason"
        );
        assert_eq!(
            pids.applied,
            Applied::NotApplied {
                why: NotApplied::Contested
            }
        );
        assert_eq!(lowered.why, refused, "memory's loss took the tier below");
        let said = crate::driver::said_here();
        let lowering: Vec<&String> = said
            .iter()
            .filter(|line| line.contains("contested") || line.contains("no longer holds"))
            .collect();
        assert_eq!(lowering.len(), 1, "one line for the lowering: {said:?}");
        assert!(
            lowering[0].contains("KnobRefused") && lowering[0].contains("pids.max"),
            "{}",
            lowering[0]
        );
        let _ = crate::reaper::reap_with_rusage(started.pid);
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        let _ = driver.settle(started.pid, ExitClass::Exited { code: 0 });
    }

    #[test]
    fn a_knob_that_cannot_be_put_back_lowers_its_resource_and_the_recheck_says_so() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let (driver, locked) = locking_driver(&dir, data.path());
        let started = driver
            .start(&spec(Some(memory_and_pids())), &berth(data.path()))
            .unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        locked.store(true, Ordering::SeqCst);
        fs::write(leaf.join("memory.max"), "max\n").unwrap();
        let recheck = driver.recheck(started.pid).expect("the bound was lowered");
        assert_eq!(
            recheck.why,
            NoLeaf::KnobRefused {
                knob: CgroupKnob::MemoryMax
            }
        );
        assert_eq!(recheck.enforcement.tier, EffectiveTier::None);
        let memory = &recheck.enforcement.resources[0];
        assert_eq!(memory.resource, BoundResource::Memory);
        assert_eq!(
            memory.applied,
            Applied::NotApplied {
                why: NotApplied::LostWhileRunning
            }
        );
        // The pids bound still holds in the leaf, which is still there.
        assert!(recheck.enforcement.leaf);
        assert!(recheck
            .enforcement
            .resources
            .iter()
            .any(|entry| entry.resource == BoundResource::Pids && entry.applied == Applied::Leaf));
        // BB9 (2): the failed re-apply is said, with what the child now runs at.
        assert!(
            crate::driver::said_here()
                .iter()
                .any(|line| line.contains("bound no longer holds (KnobRefused")),
            "the lowering is said: {:?}",
            crate::driver::said_here()
        );
        // Sticky: the same loss is not reported again, and nothing raises it.
        assert_eq!(driver.recheck(started.pid), None);
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        driver.settle(started.pid, class);
    }

    #[test]
    fn a_gone_leaf_or_a_child_seen_elsewhere_lowers_everything_the_leaf_held() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let started = driver
            .start(&spec(Some(memory_and_pids())), &berth(data.path()))
            .unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        fs::remove_dir_all(&leaf).unwrap();
        let recheck = driver.recheck(started.pid).expect("lowered");
        assert_eq!(recheck.why, NoLeaf::LeafGone);
        assert_eq!(recheck.enforcement.tier, EffectiveTier::None);
        assert!(!recheck.enforcement.leaf);
        let settled = driver.settle(started.pid, class);
        assert_eq!(
            settled.breach.expect("witnessed").drift,
            vec![Drift::LeafGone]
        );
    }

    #[test]
    fn a_lowered_memory_bound_never_promotes_a_later_kill_to_a_quota_kill() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let (driver, locked) = locking_driver(&dir, data.path());
        let started = driver
            .start(
                &spec(Some(ProcessQuota {
                    memory_max_bytes: Some(32 * MIB),
                    ..ProcessQuota::default()
                })),
                &berth(data.path()),
            )
            .unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        locked.store(true, Ordering::SeqCst);
        fs::write(leaf.join("memory.max"), "max\n").unwrap();
        assert!(driver.recheck(started.pid).is_some());
        let _ = crate::reaper::reap_with_rusage(started.pid);
        // A kill that would read as the leaf's own ceiling, had the ceiling still held.
        for file in ["memory.events", "memory.events.local"] {
            fs::write(
                leaf.join(file),
                "low 0\nhigh 3\nmax 9\noom 1\noom_kill 1\noom_group_kill 1\n",
            )
            .unwrap();
        }
        fs::write(leaf.join("memory.peak"), (32 * MIB).to_string()).unwrap();
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        let settled = driver.settle(
            started.pid,
            ExitClass::Signaled {
                signal: 9,
                core_dumped: false,
            },
        );
        assert_ne!(settled.class, ExitClass::OomKilled);
        let breach = settled.breach.expect("the drift and the counts are kept");
        assert_eq!(breach.killed, None, "never a quota kill at a lowered bound");
        assert!(breach.drift.contains(&Drift::KnobChanged {
            knob: CgroupKnob::MemoryMax
        }));
    }

    /// An old scope a dead ark of this berth ran in: a fixture directory holding the leaves it
    /// made, the second one busy, and the berth's ledger listing them (as that ark wrote it).
    fn old_scope_with_leaves(data: &Path, names: &[&str], listed: &[&str]) -> tempfile::TempDir {
        let old = own("");
        let fixture = DirFs::fixture(old.path().to_path_buf());
        for name in names {
            fixture.mkdir(Path::new(name)).unwrap();
        }
        if let Some(busy) = names.get(1) {
            let busy = old.path().join(busy);
            fs::write(busy.join("cgroup.procs"), "777\n").unwrap();
            fs::write(busy.join("cgroup.events"), "populated 1\nfrozen 0\n").unwrap();
        }
        // The ledger lives beside the berth's lock, in the 0700 enclosure directory.
        drop(berth_lock(data));
        let ledger = Ledger::of(data);
        for name in listed {
            ledger.append(&old.path().join(name)).unwrap();
        }
        old
    }

    #[test]
    fn leaves_this_berth_made_in_a_dead_arks_old_scope_are_killed_and_removed_under_the_lock() {
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let names = [
            format!("{prefix}0123456789ab-child-0"),
            format!("{prefix}0123456789ab-child-1"),
            format!("{prefix}supervisor"),
        ];
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let old = old_scope_with_leaves(data.path(), &names, &names);
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = established(&dir, data.path());
        assert_eq!(enclosure.not_delegated(), None);
        for name in &names {
            assert!(!old.path().join(name).exists(), "{name} removed");
        }
        assert_eq!(enclosure.stale_killed(), 1);
        assert_eq!(enclosure.stale_removed(), 3);
        assert_eq!(enclosure.stale_left(), 0);
        // The old scope itself was never written, and never removed.
        assert!(old.path().is_dir());
        assert_eq!(
            fs::read_to_string(old.path().join("cgroup.procs")).unwrap(),
            ""
        );
        // The ledger now lists only what this ark has made: its own supervisor leaf.
        let listed = Ledger::of(data.path()).read().unwrap();
        assert_eq!(listed, vec![dir.path().join(format!("{prefix}supervisor"))]);
        // Every leaf this ark makes is ledgered before it is made.
        let driver = BoundingDriver::with(enclosure, None, quiet_chain());
        let started = driver
            .start(
                &spec(Some(ProcessQuota {
                    pids_max: Some(16),
                    ..ProcessQuota::default()
                })),
                &berth(data.path()),
            )
            .unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        assert!(Ledger::of(data.path()).read().unwrap().contains(&leaf));
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        driver.settle(started.pid, class);
    }

    #[test]
    fn a_prefixed_leaf_not_in_the_ledger_in_an_old_scope_is_reported_and_left() {
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let listed = format!("{prefix}0123456789ab-child-0");
        let unlisted = format!("{prefix}0123456789ab-child-1");
        let old = old_scope_with_leaves(data.path(), &[&listed, &unlisted], &[&listed]);
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = established(&dir, data.path());
        assert!(
            !old.path().join(&listed).exists(),
            "the listed leaf removed"
        );
        assert!(
            old.path().join(&unlisted).is_dir(),
            "the unlisted leaf left"
        );
        assert_eq!(
            fs::read_to_string(old.path().join(&unlisted).join("cgroup.procs")).unwrap(),
            "777\n",
            "and nothing in it killed"
        );
        assert_eq!(enclosure.unlisted_left, 1);
        assert_eq!(enclosure.stale_removed(), 1);
        assert_eq!(enclosure.stale_killed(), 0);
    }

    #[test]
    fn an_old_scope_owned_by_another_uid_or_through_a_symlink_is_not_touched() {
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let names = [
            format!("{prefix}0123456789ab-child-0"),
            format!("{prefix}0123456789ab-child-1"),
        ];
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let untouched = |old: &tempfile::TempDir| {
            for name in &names {
                assert!(old.path().join(name).is_dir(), "{name} left");
            }
            assert_eq!(
                fs::read_to_string(old.path().join(names[1]).join("cgroup.procs")).unwrap(),
                "777\n"
            );
        };

        // Owned by another uid (here: an expected owner this user is not).
        let old = old_scope_with_leaves(data.path(), &names, &names);
        let dir = own(&format!("{}\n", std::process::id()));
        // SAFETY: geteuid has no preconditions.
        let other = unsafe { libc::geteuid() } + 1;
        let enclosure = Enclosure::establish_as(
            Box::new(DirFs::fixture(dir.path().to_path_buf())),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
            other,
        );
        assert_eq!(enclosure.not_delegated(), None);
        untouched(&old);
        assert_eq!(enclosure.stale_removed(), 0);
        drop(enclosure);

        // Listed through a symlink to the scope: not followed.
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let names = [
            format!("{prefix}0123456789ab-child-0"),
            format!("{prefix}0123456789ab-child-1"),
        ];
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let old = old_scope_with_leaves(data.path(), &names, &[]);
        let links = tempfile::tempdir().unwrap();
        let link = links.path().join("scope");
        std::os::unix::fs::symlink(old.path(), &link).unwrap();
        let ledger = Ledger::of(data.path());
        for name in &names {
            ledger.append(&link.join(name)).unwrap();
        }
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = established(&dir, data.path());
        assert_eq!(enclosure.stale_removed(), 0);
        for name in &names {
            assert!(old.path().join(name).is_dir(), "{name} left");
        }
        drop(enclosure);

        // A listed leaf that is a symlink to a cgroup elsewhere: not followed, not removed.
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let elsewhere = own("");
        DirFs::fixture(elsewhere.path().to_path_buf())
            .mkdir(Path::new("target"))
            .unwrap();
        let old = own("");
        let name = format!("{prefix}0123456789ab-child-0");
        std::os::unix::fs::symlink(elsewhere.path().join("target"), old.path().join(&name))
            .unwrap();
        drop(berth_lock(data.path()));
        Ledger::of(data.path())
            .append(&old.path().join(&name))
            .unwrap();
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = established(&dir, data.path());
        assert_eq!(enclosure.stale_removed(), 0);
        assert!(elsewhere.path().join("target").is_dir());
        assert!(fs::symlink_metadata(old.path().join(&name)).is_ok());
    }

    #[test]
    fn the_leaf_ledger_is_private_and_never_followed_through_a_symlink() {
        let data = tempfile::tempdir().unwrap();
        drop(berth_lock(data.path()));
        let ledger = Ledger::of(data.path());
        ledger.append(Path::new("/sys/fs/cgroup/a/b")).unwrap();
        let file = data.path().join("ark/enclosure/leaves");
        assert_eq!(fs::symlink_metadata(&file).unwrap().mode() & 0o7777, 0o600);
        fs::remove_file(&file).unwrap();
        let target = data.path().join("elsewhere");
        fs::write(&target, "/sys/fs/cgroup/x/y\n").unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        assert!(ledger.read().is_err(), "a symlinked ledger is refused");
        assert!(ledger.append(Path::new("/z")).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "/sys/fs/cgroup/x/y\n");
    }

    /// A fixture whose reads of a child leaf's `cgroup.procs` (not the supervisor leaf's) fail
    /// with `errno` while it is non-zero.
    struct ProcsFail(DirFs, Arc<std::sync::atomic::AtomicI32>);
    impl CgroupFs for ProcsFail {
        fn read(&self, rel: &Path) -> io::Result<String> {
            let errno = self.1.load(Ordering::SeqCst);
            let child_procs = rel.ends_with("cgroup.procs")
                && rel.components().count() > 1
                && !rel.to_string_lossy().contains("supervisor");
            if errno != 0 && child_procs {
                return Err(io::Error::from_raw_os_error(errno));
            }
            self.0.read(rel)
        }
        fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
            self.0.write(rel, value)
        }
        fn mkdir(&self, rel: &Path) -> io::Result<()> {
            self.0.mkdir(rel)
        }
        fn rmdir(&self, rel: &Path) -> io::Result<()> {
            self.0.rmdir(rel)
        }
        fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
            self.0.child_dirs(rel)
        }
        fn writable(&self, rel: &Path) -> bool {
            self.0.writable(rel)
        }
        fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
            self.0.open_for_join(rel)
        }
    }

    /// BB1: only "does not exist" means the leaf is gone. A read that fails for any other reason
    /// (too many open files here) is an unknown look: nothing is lowered, one line the first
    /// time, and a count at settle.
    #[test]
    fn only_a_leaf_that_does_not_exist_is_gone_and_any_other_read_error_is_unknown() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let errno = Arc::new(std::sync::atomic::AtomicI32::new(0));
        let enclosure = Enclosure::establish(
            Box::new(ProcsFail(
                DirFs::fixture(dir.path().to_path_buf()),
                Arc::clone(&errno),
            )),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
        );
        let driver = BoundingDriver::with(enclosure, None, quiet_chain());
        let started = driver
            .start(&spec(Some(memory_and_pids())), &berth(data.path()))
            .unwrap();
        let at_start = started.enforcement.clone().unwrap();
        assert_eq!(at_start.tier, EffectiveTier::Enforced);
        let unknown_lines = || {
            crate::driver::said_here()
                .into_iter()
                .filter(|line| line.contains("could not be read"))
                .count()
        };

        errno.store(libc::EMFILE, Ordering::SeqCst);
        assert_eq!(driver.recheck(started.pid), None, "unreadable is not gone");
        assert_eq!(driver.recheck(started.pid), None);
        assert_eq!(
            lock(&driver.running).get(&started.pid).unwrap().enforcement,
            at_start,
            "nothing lowered"
        );
        assert_eq!(unknown_lines(), 1, "one line, the first time");

        errno.store(libc::ENOENT, Ordering::SeqCst);
        let recheck = driver
            .recheck(started.pid)
            .expect("a leaf that does not exist is gone");
        assert_eq!(recheck.why, NoLeaf::LeafGone);

        errno.store(0, Ordering::SeqCst);
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        driver.settle(started.pid, class);
        assert!(
            crate::driver::said_here()
                .iter()
                .any(|line| line.contains("could not be read on 2 look(s)")),
            "the count at settle: {:?}",
            crate::driver::said_here()
        );
    }

    /// The raw text of a ledger file, wherever it now is.
    fn ledger_text(file: &Path) -> String {
        fs::read_to_string(file).unwrap_or_default()
    }

    /// A populated leaf `name` in the fixture scope `scope`, holding `procs`.
    fn busy_leaf(scope: &Path, name: &str, procs: &str) {
        DirFs::fixture(scope.to_path_buf())
            .mkdir(Path::new(name))
            .unwrap();
        fs::write(scope.join(name).join("cgroup.procs"), procs).unwrap();
        fs::write(
            scope.join(name).join("cgroup.events"),
            "populated 1\nfrozen 0\n",
        )
        .unwrap();
    }

    /// BB2 (1): the ledger is written through the enclosure directory the lock was taken in. An
    /// ark whose enclosure directory was replaced under it (a second ark of the berth then took
    /// a new lock in the new one) keeps writing its own ledger and never the other's.
    #[test]
    fn an_ark_whose_enclosure_directory_was_replaced_keeps_writing_its_own_ledger() {
        let data = tempfile::tempdir().unwrap();
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = established(&dir, data.path());
        let first = data.path().join("ark/enclosure");
        let moved = data.path().join("ark/enclosure-replaced");
        fs::rename(&first, &moved).unwrap();
        let second = berth_lock(data.path());
        let driver = BoundingDriver::with(enclosure, None, quiet_chain());
        let started = driver
            .start(
                &spec(Some(ProcessQuota {
                    pids_max: Some(16),
                    ..ProcessQuota::default()
                })),
                &berth(data.path()),
            )
            .unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        let line = leaf.to_string_lossy().into_owned();
        assert!(
            ledger_text(&moved.join("leaves")).contains(&line),
            "the first ark's own ledger lists its leaf"
        );
        assert!(
            !ledger_text(&first.join("leaves")).contains(&line),
            "the second ark's ledger never does"
        );
        let (class, _) = crate::reaper::reap_with_rusage(started.pid).unwrap();
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        driver.settle(started.pid, class);
        drop(second);
    }

    /// BB2 (2): before any old-scope clear, the enclosure directory's path must still be the
    /// directory the lock was taken in. Here the lock file was carried into a new directory (so
    /// the lock still proves itself) while the old directory, and its ledger, were moved away.
    #[test]
    fn an_enclosure_directory_replaced_before_establish_clears_nothing_in_an_old_scope() {
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let names = [
            format!("{prefix}0123456789ab-child-0"),
            format!("{prefix}0123456789ab-child-1"),
        ];
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let old = old_scope_with_leaves(data.path(), &names, &names);
        let lock = berth_lock(data.path());
        let held = data.path().join("ark/enclosure");
        let moved = data.path().join("ark/enclosure-replaced");
        fs::rename(&held, &moved).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&held).unwrap();
        fs::rename(moved.join("enclosure.lock"), held.join("enclosure.lock")).unwrap();
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = Enclosure::establish(
            Box::new(DirFs::fixture(dir.path().to_path_buf())),
            std::process::id(),
            &berth(data.path()),
            lock,
        );
        assert_eq!(enclosure.not_delegated(), None);
        for name in &names {
            assert!(old.path().join(name).is_dir(), "{name} left");
        }
        assert_eq!(
            fs::read_to_string(old.path().join(names[1]).join("cgroup.procs")).unwrap(),
            "777\n",
            "nothing killed"
        );
        assert!(
            crate::driver::said_here()
                .iter()
                .any(|line| line.contains("enclosure directory was replaced")),
            "{:?}",
            crate::driver::said_here()
        );
    }

    /// BB2 (3): a listed leaf is never killed or removed when it is ark's own cgroup or an
    /// ancestor of it, or when ark's own pid is in its subtree.
    #[test]
    fn a_listed_leaf_that_is_an_ancestor_of_ark_or_holds_ark_is_left() {
        // ark starts inside a dead ark's leaf: the leaf is an ancestor of ark's own cgroup.
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let outer = own("");
        let name = format!("{prefix}0123456789ab-child-0");
        busy_leaf(outer.path(), &name, "");
        let inner = outer.path().join(&name).join("inner");
        fs::create_dir(&inner).unwrap();
        for (file, text) in [
            ("cgroup.procs", format!("{}\n", std::process::id())),
            ("cgroup.controllers", "cpu memory pids\n".to_string()),
            ("cgroup.subtree_control", String::new()),
            ("cgroup.type", "domain\n".to_string()),
        ] {
            fs::write(inner.join(file), text).unwrap();
        }
        drop(berth_lock(data.path()));
        Ledger::of(data.path())
            .append(&outer.path().join(&name))
            .unwrap();
        let enclosure = established_at(&inner, data.path());
        assert_eq!(enclosure.not_delegated(), None);
        assert!(outer.path().join(&name).is_dir(), "the ancestor is left");
        assert_eq!(
            fs::read_to_string(inner.join(format!("{prefix}supervisor/cgroup.procs"))).unwrap(),
            std::process::id().to_string(),
            "ark was not killed with it"
        );
        drop(enclosure);

        // A listed leaf whose subtree holds ark's own pid.
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let old = own("");
        let name = format!("{prefix}0123456789ab-child-0");
        busy_leaf(old.path(), &name, &format!("{}\n", std::process::id()));
        drop(berth_lock(data.path()));
        Ledger::of(data.path())
            .append(&old.path().join(&name))
            .unwrap();
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = established(&dir, data.path());
        assert!(
            old.path().join(&name).is_dir(),
            "a leaf holding ark is left"
        );
        assert_eq!(
            fs::read_to_string(old.path().join(&name).join("cgroup.procs")).unwrap(),
            format!("{}\n", std::process::id()),
            "and not killed"
        );
        assert!(enclosure.stale_left() >= 1);
    }

    /// An enclosure established in the fixture directory `at` (not a tempdir of its own).
    fn established_at(at: &Path, data: &Path) -> Enclosure {
        Enclosure::establish(
            Box::new(DirFs::fixture(at.to_path_buf())),
            std::process::id(),
            &berth(data),
            berth_lock(data),
        )
    }

    /// BB2 (4): the current scope is told by device and inode, never by its string: a ledger line
    /// that names ark's own scope through another path is not an old scope.
    #[test]
    fn the_current_scope_named_by_another_path_is_not_an_old_scope() {
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let dir = own(&format!("{}\n", std::process::id()));
        let links = tempfile::tempdir().unwrap();
        let alias = links.path().join("alias");
        std::os::unix::fs::symlink(dir.path().parent().unwrap(), &alias).unwrap();
        let aliased = alias
            .join(dir.path().file_name().unwrap())
            .join(format!("{prefix}supervisor"));
        drop(berth_lock(data.path()));
        Ledger::of(data.path()).append(&aliased).unwrap();
        let enclosure = established(&dir, data.path());
        assert_eq!(enclosure.not_delegated(), None);
        assert_eq!(
            enclosure.stale_left(),
            0,
            "nothing was judged an old scope's"
        );
        assert!(
            !crate::driver::said_here()
                .iter()
                .any(|line| line.contains("old scope")),
            "{:?}",
            crate::driver::said_here()
        );
    }

    /// A fixture that is not on a cgroup2 filesystem.
    struct OffCgroup2(DirFs);
    impl CgroupFs for OffCgroup2 {
        fn read(&self, rel: &Path) -> io::Result<String> {
            self.0.read(rel)
        }
        fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
            self.0.write(rel, value)
        }
        fn mkdir(&self, rel: &Path) -> io::Result<()> {
            self.0.mkdir(rel)
        }
        fn rmdir(&self, rel: &Path) -> io::Result<()> {
            self.0.rmdir(rel)
        }
        fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
            self.0.child_dirs(rel)
        }
        fn writable(&self, rel: &Path) -> bool {
            self.0.writable(rel)
        }
        fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
            self.0.open_for_join(rel)
        }
        fn root(&self) -> Option<PathBuf> {
            self.0.root()
        }
        fn open_at(&self, root: &Path) -> Option<Box<dyn CgroupFs>> {
            self.0.open_at(root)
        }
        fn mount(&self) -> Option<PathBuf> {
            self.0.mount()
        }
        fn membership(&self, pid: u32) -> Option<String> {
            self.0.membership(pid)
        }
    }

    /// BB2 (5): an old scope must be on a cgroup2 filesystem, and a ledger line that is relative,
    /// carries a `..`, or is not under the cgroup mount ark is in is dropped and counted.
    #[test]
    fn a_ledger_line_off_the_mount_or_a_scope_off_cgroup2_is_never_acted_on() {
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let old = own("");
        let name = format!("{prefix}0123456789ab-child-0");
        busy_leaf(old.path(), &name, "777\n");
        let scope_name = old.path().file_name().unwrap();
        let dotted = old.path().join("..").join(scope_name).join(&name);
        drop(berth_lock(data.path()));
        let ledger = Ledger::of(data.path());
        ledger.append(&dotted).unwrap();
        ledger
            .append(Path::new(&format!("relative/{name}")))
            .unwrap();
        ledger
            .append(Path::new(&format!("/nonexistent-mount/scope/{name}")))
            .unwrap();
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = established(&dir, data.path());
        assert!(
            old.path().join(&name).is_dir(),
            "a `..` line is never acted on"
        );
        assert_eq!(
            fs::read_to_string(old.path().join(&name).join("cgroup.procs")).unwrap(),
            "777\n"
        );
        assert!(
            crate::driver::said_here()
                .iter()
                .any(|line| line.contains("3 line(s)") && line.contains("dropped")),
            "{:?}",
            crate::driver::said_here()
        );
        drop(enclosure);

        // A well-formed line, in a scope not on a cgroup2 filesystem: left.
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let old = own("");
        let name = format!("{prefix}0123456789ab-child-0");
        busy_leaf(old.path(), &name, "777\n");
        drop(berth_lock(data.path()));
        Ledger::of(data.path())
            .append(&old.path().join(&name))
            .unwrap();
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = Enclosure::establish(
            Box::new(OffCgroup2(DirFs::fixture(dir.path().to_path_buf()))),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
        );
        assert_eq!(enclosure.not_delegated(), None);
        assert!(old.path().join(&name).is_dir(), "left off cgroup2");
        assert_eq!(
            fs::read_to_string(old.path().join(&name).join("cgroup.procs")).unwrap(),
            "777\n"
        );
    }

    /// BB2 (6): the enclosure directory must be 0700. A wider one refuses the ledger, and the
    /// refusal names the cure.
    #[test]
    fn an_enclosure_directory_open_to_others_refuses_the_ledger_and_names_the_cure() {
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let names = [
            format!("{prefix}0123456789ab-child-0"),
            format!("{prefix}0123456789ab-child-1"),
        ];
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let old = old_scope_with_leaves(data.path(), &names, &names);
        let lock = berth_lock(data.path());
        let enclosure_dir = data.path().join("ark/enclosure");
        fs::set_permissions(&enclosure_dir, fs::Permissions::from_mode(0o750)).unwrap();
        let refused = Ledger::of(data.path()).read().unwrap_err();
        assert!(refused.to_string().contains("chmod 700"), "{refused}");
        let dir = own(&format!("{}\n", std::process::id()));
        let _enclosure = Enclosure::establish(
            Box::new(DirFs::fixture(dir.path().to_path_buf())),
            std::process::id(),
            &berth(data.path()),
            lock,
        );
        for name in &names {
            assert!(old.path().join(name).is_dir(), "{name} left");
        }
        assert!(
            crate::driver::said_here()
                .iter()
                .any(|line| line.contains("chmod 700")),
            "{:?}",
            crate::driver::said_here()
        );
    }

    /// BB3: a rewrite interrupted before it commits leaves the old ledger readable and complete.
    #[test]
    fn a_ledger_rewrite_interrupted_before_the_rename_leaves_the_old_ledger_whole() {
        let data = tempfile::tempdir().unwrap();
        drop(berth_lock(data.path()));
        let ledger = Ledger::of(data.path());
        let (one, two) = (
            PathBuf::from("/sys/fs/cgroup/a/ark-x-one"),
            PathBuf::from("/sys/fs/cgroup/a/ark-x-two"),
        );
        ledger.append(&one).unwrap();
        ledger.append(&two).unwrap();
        assert!(ledger.rewrite_stopping(&[one.clone()]).is_err());
        assert_eq!(ledger.read().unwrap(), vec![one.clone(), two.clone()]);
        // And a rewrite that completes replaces it whole, leaving no temporary file.
        ledger.rewrite(&[two.clone()]).unwrap();
        assert_eq!(ledger.read().unwrap(), vec![two]);
        let names: Vec<String> = fs::read_dir(data.path().join("ark/enclosure"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name != "enclosure.lock")
            .collect();
        assert_eq!(names, vec!["leaves".to_string()]);
    }

    /// BB4: a ledger that cannot be written does not refuse the leaf. The child is bounded at its
    /// tier (one line, the first time this ark meets it), and after this ark dies the next one
    /// reports the unlisted leaf and leaves it.
    #[test]
    fn an_unwritable_ledger_still_bounds_the_child_and_a_later_ark_leaves_its_leaf() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain())
            .with_swap_total(None);
        // The ledger becomes unwritable (a directory in its place: refused for any uid).
        let ledger = data.path().join("ark/enclosure/leaves");
        let saved = data.path().join("ark/enclosure/leaves.saved");
        fs::rename(&ledger, &saved).unwrap();
        fs::create_dir(&ledger).unwrap();
        let quota = ProcessQuota {
            require_tier: Some(EffectiveTier::Enforced),
            ..memory_and_pids()
        };
        let mut pids = Vec::new();
        for _ in 0..2 {
            let started = driver
                .start(&spec(Some(quota.clone())), &berth(data.path()))
                .expect("a child requiring Enforced starts at Enforced without the ledger");
            let enforcement = started.enforcement.clone().unwrap();
            assert_eq!(enforcement.tier, EffectiveTier::Enforced);
            assert_eq!(enforcement.no_leaf, None);
            pids.push(started.pid);
        }
        let said: Vec<String> = crate::driver::said_here()
            .into_iter()
            .filter(|line| line.contains("leaf ledger could not be written"))
            .collect();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("reports and leaves"), "{}", said[0]);
        for pid in pids {
            let _ = crate::reaper::reap_with_rusage(pid);
        }
        let child_leaf = leaf_of(&dir, data.path(), 0);
        // ark is "killed": its lock is released, nothing of its enclosure is released.
        drop(driver.enclosure.lock().unwrap()._lock.take());
        std::mem::forget(driver);
        fs::remove_dir(&ledger).unwrap();
        fs::rename(&saved, &ledger).unwrap();
        // The next ark of the berth starts in another scope.
        let next = own(&format!("{}\n", std::process::id()));
        let enclosure = established(&next, data.path());
        assert_eq!(enclosure.not_delegated(), None);
        assert!(child_leaf.is_dir(), "the unlisted leaf is left");
        assert_eq!(
            enclosure.unlisted_left, 2,
            "both unlisted child leaves reported"
        );
        assert!(crate::driver::said_here()
            .iter()
            .any(|line| { line.contains("its ledger does not list it; it is left") }));
    }

    #[test]
    fn an_interrupted_ledger_retry_keeps_the_unattempted_leaves() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let enclosure = Enclosure::establish(
            Box::new(DirFs::fixture(dir.path().to_path_buf())),
            std::process::id(),
            &berth(data.path()),
            berth_lock(data.path()),
        );
        assert_eq!(enclosure.not_delegated(), None);
        let first = dir.path().join("first");
        let last = dir.path().join("last");
        // An unencodable line forces a failure midway through retry, even as root.
        let broken = dir.path().join("broken\nline");
        lock(&enclosure.unledgered).extend([first.clone(), broken.clone(), last.clone()]);
        enclosure.ledger_before_mkdir("new");
        assert_eq!(*lock(&enclosure.unledgered), [broken, last.clone()]);
        lock(&enclosure.unledgered)[0] = dir.path().join("repaired");
        enclosure.ledger_before_mkdir("next");
        assert!(lock(&enclosure.unledgered).is_empty());
        let listed = Ledger::of(data.path()).read().unwrap();
        assert_eq!(listed.iter().filter(|p| **p == first).count(), 1);
        assert!(listed.contains(&last));
    }

    /// BD1, BD2: the unwritable-ledger line names the leaf that was not recorded and says what a
    /// later ark does with it (one started in this same cgroup clears it as usual; one started
    /// elsewhere reports and leaves it). Once the ledger can be written again, the leaves this
    /// ark could not record are recorded, and that is said once.
    #[test]
    fn an_unrecorded_leaf_is_named_and_recorded_once_the_ledger_can_be_written_again() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let lock = berth_lock(data.path());
        // A directory where the ledger file should be: refused for any uid, and a rewrite by
        // rename cannot replace it either.
        let ledger = data.path().join("ark/enclosure/leaves");
        fs::create_dir(&ledger).unwrap();
        let enclosure = Enclosure::establish(
            Box::new(DirFs::fixture(dir.path().to_path_buf())),
            std::process::id(),
            &berth(data.path()),
            lock,
        );
        assert_eq!(enclosure.not_delegated(), None);
        let supervisor = dir
            .path()
            .join(format!("{}supervisor", leaf_prefix(&berth(data.path()))));
        let said: Vec<String> = crate::driver::said_here()
            .into_iter()
            .filter(|line| line.contains("leaf ledger could not be written"))
            .collect();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].contains(&supervisor.display().to_string()),
            "the line names the leaf not recorded: {}",
            said[0]
        );
        assert!(
            said[0].contains("same cgroup") && said[0].contains("reports and leaves"),
            "the line says what each later ark does: {}",
            said[0]
        );
        assert!(!said[0].contains("none of them"), "{}", said[0]);
        // The ledger becomes writable again: the next leaf is recorded, and with it the leaf
        // that was not.
        fs::remove_dir(&ledger).unwrap();
        let driver = BoundingDriver::with(enclosure, None, quiet_chain()).with_swap_total(None);
        let started = driver
            .start(&spec(Some(memory_and_pids())), &berth(data.path()))
            .unwrap();
        let child = leaf_of(&dir, data.path(), 0);
        let listed = Ledger::of(data.path()).read().unwrap();
        assert!(listed.contains(&child), "{listed:?}");
        assert!(
            listed.contains(&supervisor),
            "recorded once writable: {listed:?}"
        );
        let again: Vec<String> = crate::driver::said_here()
            .into_iter()
            .filter(|line| line.contains("leaf ledger can be written again"))
            .collect();
        assert_eq!(again.len(), 1, "{again:?}");
        assert!(again[0].contains("1 leaf"), "{}", again[0]);
        let _ = crate::reaper::reap_with_rusage(started.pid);
        fs::write(child.join("cgroup.procs"), "").unwrap();
        let _ = driver.settle(started.pid, ExitClass::Exited { code: 0 });
    }

    /// BB4: the ledger's growth is bounded. Past [`Ledger::COMPACT_AT`] lines an append keeps only
    /// the leaves that still exist, and the one just written (its leaf is made after it).
    #[test]
    fn the_ledger_compacts_past_its_stated_count() {
        let data = tempfile::tempdir().unwrap();
        drop(berth_lock(data.path()));
        let ledger = Ledger::of(data.path());
        let scope = tempfile::tempdir().unwrap();
        let alive = scope.path().join("ark-x-alive");
        fs::create_dir(&alive).unwrap();
        ledger.append(&alive).unwrap();
        for n in 0..100 {
            ledger
                .append(&scope.path().join(format!("ark-x-gone-{n}")))
                .unwrap();
        }
        let last = scope.path().join("ark-x-last");
        ledger.append(&last).unwrap();
        let lines = ledger.read().unwrap();
        assert!(lines.len() <= 64, "{} lines", lines.len());
        assert!(lines.contains(&alive), "a leaf that exists stays listed");
        assert!(lines.contains(&last), "the leaf just written stays listed");
    }

    /// BD3: compaction drops an entry only when its leaf is not found. A leaf whose stat fails for
    /// another reason (here a symlink loop in its path, which fails for any uid) stays listed.
    #[test]
    fn compaction_keeps_an_entry_whose_stat_fails_for_a_reason_other_than_not_found() {
        let data = tempfile::tempdir().unwrap();
        drop(berth_lock(data.path()));
        let ledger = Ledger::of(data.path());
        let scope = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("loop", scope.path().join("loop")).unwrap();
        let unreadable = scope.path().join("loop").join("ark-x-unreadable");
        let stat = fs::symlink_metadata(&unreadable).unwrap_err();
        assert_ne!(stat.kind(), io::ErrorKind::NotFound, "{stat}");
        ledger.append(&unreadable).unwrap();
        for n in 0..100 {
            ledger
                .append(&scope.path().join(format!("ark-x-gone-{n}")))
                .unwrap();
        }
        let lines = ledger.read().unwrap();
        assert!(lines.len() <= 64, "{} lines", lines.len());
        assert!(
            lines.contains(&unreadable),
            "an entry whose stat failed but not as not-found keeps its proof"
        );
    }

    /// BB6 (recorded, not built): a put-back can block, and can itself cause the kill. When it
    /// does, the witness of that kill still carries the put-back as drift: a quota kill right
    /// after ark rewrote the ceiling is never read as a plain one.
    #[test]
    fn a_kill_after_a_put_back_carries_the_knob_changed_drift() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain())
            .with_swap_total(None);
        let started = driver
            .start(&spec(Some(memory_and_pids())), &berth(data.path()))
            .unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        fs::write(leaf.join("memory.max"), "max\n").unwrap();
        assert_eq!(driver.recheck(started.pid), None, "put back, the tier held");
        let _ = crate::reaper::reap_with_rusage(started.pid);
        // The put-back ceiling then kills the child.
        for file in ["memory.events", "memory.events.local"] {
            fs::write(
                leaf.join(file),
                "low 0\nhigh 3\nmax 9\noom 1\noom_kill 1\noom_group_kill 1\n",
            )
            .unwrap();
        }
        fs::write(leaf.join("memory.peak"), (32 * MIB).to_string()).unwrap();
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        let settled = driver.settle(
            started.pid,
            ExitClass::Signaled {
                signal: 9,
                core_dumped: false,
            },
        );
        let breach = settled
            .breach
            .expect("the kill and the drift are witnessed");
        assert!(
            breach.drift.contains(&Drift::KnobChanged {
                knob: CgroupKnob::MemoryMax
            }),
            "{breach:?}"
        );
    }

    /// BB8: a knob put back on four consecutive looks, then found as written, keeps the tier;
    /// the quiet look ends the run, so four more put-backs still keep it.
    #[test]
    fn four_contested_looks_then_a_quiet_one_keep_the_tier() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let started = driver
            .start(&spec(Some(memory_and_pids())), &berth(data.path()))
            .unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        for _ in 0..2 {
            for _ in 0..(ark_core::drift::CONTESTED_TICKS - 1) {
                fs::write(leaf.join("memory.max"), "max\n").unwrap();
                assert_eq!(driver.recheck(started.pid), None, "put back, the tier held");
            }
            // The knob reads as written: the run ends.
            assert_eq!(driver.recheck(started.pid), None);
        }
        // BD6: the tier the child holds after the looks, read from the driver's record (the
        // start's record would read Enforced whatever the looks did).
        assert_eq!(
            lock(&driver.running)
                .get(&started.pid)
                .unwrap()
                .enforcement
                .tier,
            EffectiveTier::Enforced,
            "the tier after the looks"
        );
        let _ = crate::reaper::reap_with_rusage(started.pid);
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        let _ = driver.settle(started.pid, ExitClass::Exited { code: 0 });
    }

    /// BD6: an unknown look between contested looks neither counts toward the run nor ends it:
    /// three put-backs, an unknown look, a fourth put-back keep the tier; the fifth lowers it.
    #[test]
    fn an_unknown_look_between_contested_looks_neither_counts_nor_resets() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let started = driver
            .start(&spec(Some(memory_and_pids())), &berth(data.path()))
            .unwrap();
        let leaf = leaf_of(&dir, data.path(), 0);
        let knob = leaf.join("memory.max");
        let contested = |driver: &BoundingDriver| {
            fs::write(&knob, "max\n").unwrap();
            driver.recheck(started.pid)
        };
        for _ in 0..3 {
            assert_eq!(contested(&driver), None);
        }
        // An unknown look: the knob cannot be read for a reason other than "not found".
        let written = fs::read_to_string(&knob).unwrap();
        fs::remove_file(&knob).unwrap();
        fs::create_dir(&knob).unwrap();
        assert_eq!(
            driver.recheck(started.pid),
            None,
            "an unknown look lowers nothing"
        );
        fs::remove_dir(&knob).unwrap();
        fs::write(&knob, &written).unwrap();
        // Counted as a put-back, this would be the fifth.
        assert_eq!(contested(&driver), None, "the unknown look did not count");
        assert_eq!(
            lock(&driver.running)
                .get(&started.pid)
                .unwrap()
                .enforcement
                .tier,
            EffectiveTier::Enforced
        );
        // Reset by it, this would be the second.
        let lowered = contested(&driver).expect("the unknown look did not end the run");
        assert_eq!(lowered.enforcement.tier, EffectiveTier::None);
        let _ = crate::reaper::reap_with_rusage(started.pid);
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        let _ = driver.settle(started.pid, ExitClass::Exited { code: 0 });
    }

    /// BB8: a knob put back on five consecutive looks lowers its resource with its own reason;
    /// a child that required the tier is withdrawn. The first put-back and the lowering are
    /// said; the total is said at settle.
    #[test]
    fn five_contested_looks_lower_the_resource_and_withdraw_a_child_that_required_it() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let started = driver
            .start(&spec(Some(memory_and_pids())), &berth(data.path()))
            .unwrap();
        assert_eq!(
            started.enforcement.as_ref().unwrap().tier,
            EffectiveTier::Enforced
        );
        let leaf = leaf_of(&dir, data.path(), 0);
        for _ in 0..(ark_core::drift::CONTESTED_TICKS - 1) {
            fs::write(leaf.join("memory.max"), "max\n").unwrap();
            assert_eq!(driver.recheck(started.pid), None);
        }
        fs::write(leaf.join("memory.max"), "max\n").unwrap();
        let lowered = driver
            .recheck(started.pid)
            .expect("the fifth contested look lowers");
        let contested = NoLeaf::KnobContested {
            knob: CgroupKnob::MemoryMax,
        };
        assert_eq!(lowered.why, contested);
        let memory = lowered
            .enforcement
            .resources
            .iter()
            .find(|resource| resource.resource == BoundResource::Memory)
            .unwrap();
        assert_eq!(
            memory.applied,
            Applied::NotApplied {
                why: NotApplied::Contested
            }
        );
        assert_eq!(memory.leaf_refused, Some(contested));
        assert_ne!(lowered.enforcement.tier, EffectiveTier::Enforced);
        assert!(
            ark_core::drift::must_stop(&lowered.enforcement, Some(&EffectiveTier::Enforced)),
            "a child that required enforced is withdrawn"
        );
        let said = crate::driver::said_here();
        assert_eq!(
            said.iter()
                .filter(|line| line.contains("memory.max changed in its leaf"))
                .count(),
            1,
            "the first put-back is said once: {said:?}"
        );
        assert!(
            said.iter()
                .any(|line| line.contains("contested") && line.contains("memory.max")),
            "the lowering is said: {said:?}"
        );
        let _ = crate::reaper::reap_with_rusage(started.pid);
        fs::write(leaf.join("cgroup.procs"), "").unwrap();
        let _ = driver.settle(started.pid, ExitClass::Exited { code: 0 });
        assert!(
            crate::driver::said_here()
                .iter()
                .any(|line| line.contains(&format!(
                    "memory.max was put back {} times",
                    ark_core::drift::CONTESTED_TICKS
                ))),
            "the total is said at settle"
        );
    }

    /// A fixture whose membership read fails, as an unreadable `/proc/<pid>/cgroup` does.
    struct NoMembership(DirFs);
    impl CgroupFs for NoMembership {
        fn read(&self, rel: &Path) -> io::Result<String> {
            self.0.read(rel)
        }
        fn write(&self, rel: &Path, value: &str) -> io::Result<()> {
            self.0.write(rel, value)
        }
        fn mkdir(&self, rel: &Path) -> io::Result<()> {
            self.0.mkdir(rel)
        }
        fn rmdir(&self, rel: &Path) -> io::Result<()> {
            self.0.rmdir(rel)
        }
        fn child_dirs(&self, rel: &Path) -> io::Result<Vec<String>> {
            self.0.child_dirs(rel)
        }
        fn writable(&self, rel: &Path) -> bool {
            self.0.writable(rel)
        }
        fn open_for_join(&self, rel: &Path) -> io::Result<OwnedFd> {
            self.0.open_for_join(rel)
        }
        fn membership(&self, _pid: u32) -> Option<String> {
            None
        }
    }

    /// BB9 (3): a membership that cannot be read is unknown, never "left its leaf", even when
    /// ark knows its own cgroup.
    #[test]
    fn an_unreadable_membership_is_unknown_and_never_left_leaf() {
        let dir = own("");
        let fixture = DirFs::fixture(dir.path().to_path_buf());
        fixture.mkdir(Path::new("leaf")).unwrap();
        let held = vec![KnobWrite {
            knob: CgroupKnob::MemoryMax,
            value: (32 * MIB).to_string(),
        }];
        fs::write(dir.path().join("leaf/memory.max"), (32 * MIB).to_string()).unwrap();
        let fs = NoMembership(fixture);
        let (seen, unread) = observe(&fs, "leaf", &held, Some("/fixture-own"), 4242);
        assert_eq!(seen.presence, Presence::Exists);
        assert_eq!(seen.member, Membership::Unknown);
        assert_eq!(unread, None);
        assert!(
            !judge_drift(&held, &seen).contains(&Drift::LeftLeaf),
            "an unread membership is never taken as having left"
        );
    }

    /// BB9 (4): a lock that is not this berth's clears nothing in an old scope, even one the
    /// held ledger lists.
    #[test]
    fn an_old_scope_is_never_cleared_without_proof_of_this_berths_lock() {
        let data = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let names = [
            format!("{prefix}0123456789ab-child-0"),
            format!("{prefix}0123456789ab-child-1"),
        ];
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let old = old_scope_with_leaves(data.path(), &names, &names);
        // The other berth's ledger lists the same leaves: only the proof stands between them.
        drop(berth_lock(elsewhere.path()));
        let other = Ledger::of(elsewhere.path());
        for name in &names {
            other.append(&old.path().join(name)).unwrap();
        }
        let dir = own(&format!("{}\n", std::process::id()));
        let enclosure = Enclosure::establish(
            Box::new(DirFs::fixture(dir.path().to_path_buf())),
            std::process::id(),
            &berth(data.path()),
            berth_lock(elsewhere.path()),
        );
        assert_eq!(enclosure.not_delegated(), Some(NoLeaf::NoBerthLock));
        for name in &names {
            assert!(old.path().join(name).is_dir(), "{name} left");
        }
        assert_eq!(
            fs::read_to_string(old.path().join(names[1]).join("cgroup.kill")).unwrap(),
            "",
            "the busy leaf was never killed"
        );
        assert_eq!(
            (
                enclosure.stale_killed(),
                enclosure.stale_removed(),
                enclosure.stale_left()
            ),
            (0, 0, 0)
        );
    }
}
