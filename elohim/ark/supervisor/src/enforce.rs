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
//! ├── ark-<berth>-<child>-<n>   one leaf per bounded child start, beside the supervisor leaf
//! └── …
//! ```
//!
//! cgroup v2 forbids a non-root cgroup from holding processes and enabling controllers for its
//! children at once. So ark first moves ITSELF into `<own>/ark-<berth>-supervisor`, then enables
//! the controllers it needs in `<own>/cgroup.subtree_control`, then creates a leaf per child
//! beside its own. `<berth>` is the first 12 hex of the SHA-256 of the berth's data root, so two
//! berths never mistake each other's leaves; `<n>` is a per-driver counter.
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
//! forked exits; the supervisor spawns from the child's own supervision thread, which outlives
//! the child. Children that declare no bound are started exactly as before: no leaf, no process
//! group, no parent-death signal.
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
//! | how the resource holds                                              | tier       |
//! |---------------------------------------------------------------------|------------|
//! | every knob written and read back in the child's leaf                | Enforced   |
//! | memory by the data rlimit; a share by nice, or by the inherited nice | Bounded    |
//! | only an outer enforcer's limit over the whole group                  | Delegated  |
//! | nothing (pids or a cpu ceiling with no leaf and no outer)            | None       |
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
//! printed, never left in silence, and stays for the next start. On establishing, ark removes
//! empty leaves a previous ark of the same berth left, and prints how many it could not remove.
//! [`BoundingDriver`]'s drop releases the enclosure: it disables the controllers it enabled,
//! moves ark back into `<own>` and removes its supervisor leaf.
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
        fd::{AsRawFd, OwnedFd},
        unix::{fs::OpenOptionsExt, process::CommandExt},
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use ark_core::{
    berth::Berth,
    enforce::{
        child_bound, classify_exit, decide_tier, event_count, fallback, outer_for, plan_writes,
        planned_memory_max, read_back_matches, swap_knob_satisfied, unbounded, unexpressible,
        Applied, BoundResource, CgroupKnob, ChildBound, Enforcement, KnobNote, LeafEvents, NoLeaf,
        NotApplied, ResourceEnforcement,
    },
    exit::ExitClass,
    limits::{BoundaryKind, CgroupState, LimitChain},
    manifest::{ChildSpec, RuntimeEnvelope},
    passport::EffectiveTier,
    sample::ProcessSample,
};
use sha2::{Digest, Sha256};

use crate::{
    driver::{require_tier, Driver, DriverError, Fingerprint, Settled, Started},
    native::{launch, NativeDriver},
};

/// How long cleanup waits for a reaped child's descendants to leave its leaf.
const LEAF_DRAIN: Duration = Duration::from_secs(2);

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
            let procs = fs::read_to_string(dir.join("cgroup.procs")).unwrap_or_default();
            if !procs.trim().is_empty() {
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
    fs: Box<dyn CgroupFs>,
    prefix: String,
    supervisor: Option<String>,
    enabled: BTreeSet<String>,
    not_delegated: Option<NoLeaf>,
    pid: u32,
    stale_left: u32,
}

impl std::fmt::Debug for Enclosure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Enclosure")
            .field("prefix", &self.prefix)
            .field("enabled", &self.enabled)
            .field("not_delegated", &self.not_delegated)
            .field("stale_left", &self.stale_left)
            .finish_non_exhaustive()
    }
}

impl Enclosure {
    /// Sense this process's own cgroup from its limit chain and establish there.
    pub fn sense(chain: &LimitChain, berth: &Berth) -> Self {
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
        match own {
            Some(own) => Self::establish(Box::new(DirFs::at(own)), std::process::id(), berth),
            None => Self::refused(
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
            fs,
            prefix: leaf_prefix(berth),
            supervisor: None,
            enabled: BTreeSet::new(),
            not_delegated: Some(why),
            pid: std::process::id(),
            stale_left: 0,
        }
    }

    /// Establish in the cgroup `fs` is rooted at, as process `pid`: check it is dedicated and
    /// delegated, move `pid` into its own leaf, enable controllers, and clear this berth's empty
    /// stale leaves. Any check that fails touches nothing and records why.
    pub fn establish(fs: Box<dyn CgroupFs>, pid: u32, berth: &Berth) -> Self {
        let mut enclosure = Self {
            fs,
            prefix: leaf_prefix(berth),
            supervisor: None,
            enabled: BTreeSet::new(),
            not_delegated: None,
            pid,
            stale_left: 0,
        };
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
        let supervisor = format!("{}supervisor", self.prefix);
        let leaf = Path::new(&supervisor);
        if !children.contains(&supervisor) {
            self.fs.mkdir(leaf).map_err(|_| NoLeaf::SelfMoveFailed)?;
        }
        self.fs
            .write(&leaf.join("cgroup.procs"), &self.pid.to_string())
            .map_err(|_| NoLeaf::SelfMoveFailed)?;
        let moved = self
            .fs
            .read(&leaf.join("cgroup.procs"))
            .map(|text| text.split_whitespace().any(|p| p == self.pid.to_string()))
            .unwrap_or(false);
        if !moved {
            return Err(NoLeaf::SelfMoveFailed);
        }
        self.supervisor = Some(supervisor.clone());
        // Enable what the parent offers us.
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
            self.fs
                .write(Path::new("cgroup.subtree_control"), &line)
                .map_err(|_| NoLeaf::EnableFailed)?;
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
        // Leaves a previous ark of this berth left: remove the empty ones, count the rest.
        for name in children {
            if name == supervisor {
                continue;
            }
            if self.fs.rmdir(Path::new(&name)).is_err() {
                self.stale_left += 1;
            }
        }
        if self.stale_left > 0 {
            eprintln!(
                "ark: {} leaf(s) left by a previous ark of this berth are not empty and were kept",
                self.stale_left
            );
        }
        Ok(())
    }

    /// Why no leaf can be made, or `None` when the enclosure is established.
    pub fn not_delegated(&self) -> Option<NoLeaf> {
        self.not_delegated
    }

    /// The controllers enabled for ark's leaves.
    pub fn enabled(&self) -> &BTreeSet<String> {
        &self.enabled
    }

    /// Non-empty leaves of a previous ark of this berth that were kept.
    pub fn stale_left(&self) -> u32 {
        self.stale_left
    }

    /// Undo [`Enclosure::establish`]: disable the controllers, move ark back into `<own>` and
    /// remove its supervisor leaf. Child leaves still present make this fail, and it says so.
    pub fn release(&mut self) -> Result<(), String> {
        let Some(supervisor) = self.supervisor.take() else {
            return Ok(());
        };
        if !self.enabled.is_empty() {
            let line = self
                .enabled
                .iter()
                .map(|controller| format!("-{controller}"))
                .collect::<Vec<_>>()
                .join(" ");
            self.fs
                .write(Path::new("cgroup.subtree_control"), &line)
                .map_err(|error| format!("disabling controllers: {error}"))?;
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
    pub fn sense(berth: &Berth, envelope: Option<RuntimeEnvelope>) -> Self {
        let chain = elohim_device_runtime::limits::sense();
        let enclosure = Enclosure::sense(&chain, berth);
        match enclosure.not_delegated() {
            None => eprintln!(
                "ark: children are bounded in leaves of ark's own cgroup ({})",
                enclosure
                    .enabled()
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            Some(why) => eprintln!(
                "ark: no leaf for children ({why:?}); a bound falls back to rlimit and nice"
            ),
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
            "{}{}-{}",
            enclosure.prefix,
            leaf_component(&spec.name),
            self.seq.fetch_add(1, Ordering::SeqCst)
        );
        if enclosure.fs.mkdir(Path::new(&name)).is_err() {
            for resource in bound.resources() {
                refused.insert(resource, NoLeaf::LeafCreateFailed);
            }
            return LeafApplied {
                leaf: None,
                refused,
                notes,
                memory_max_held: false,
            };
        }
        let mut memory_max_held = false;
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
                Ok(()) => enclosure
                    .fs
                    .read(&file)
                    .is_ok_and(|read| read_back_matches(write, &read)),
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
        }
    }

    fn events(enclosure: &Enclosure, leaf: &str) -> LeafEvents {
        let read = |file: &str| enclosure.fs.read(&Path::new(leaf).join(file)).ok();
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
        }
    }

    fn remove_leaf(enclosure: &Enclosure, leaf: &str) -> bool {
        let deadline = Instant::now() + LEAF_DRAIN;
        loop {
            if enclosure.fs.rmdir(Path::new(leaf)).is_ok() {
                return true;
            }
            let populated = enclosure
                .fs
                .read(&Path::new(leaf).join("cgroup.events"))
                .ok()
                .and_then(|text| event_count(&text, "populated"));
            if Instant::now() >= deadline
                || populated == Some(0) && enclosure.fs.rmdir(Path::new(leaf)).is_err()
            {
                return false;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for BoundingDriver {
    fn drop(&mut self) {
        let mut enclosure = match self.enclosure.lock() {
            Ok(enclosure) => enclosure,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Err(why) = enclosure.release() {
            eprintln!("ark: could not release ark's own cgroup: {why}");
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
            // SAFETY (each call below): between fork and exec only async-signal-safe functions
            // may run. `write`, `setpgid`, `prctl`, `getppid`, `setrlimit` and `setpriority` are
            // all async-signal-safe system calls; every argument is a plain integer or a pointer
            // to a value on this frame's stack (`b"0"` is static), and nothing here allocates
            // (`io::Error::last_os_error` stores the errno inline).
            if let Some(fd) = self.join_fd {
                // Moves this process into the leaf before the program runs.
                if unsafe { libc::write(fd, b"0".as_ptr().cast(), 1) } != 1 {
                    return Err(io::Error::last_os_error());
                }
            }
            if unsafe { libc::setpgid(0, 0) } != 0 {
                return Err(io::Error::last_os_error());
            }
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
            if unsafe { libc::getppid() } != self.parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            if let Some(bytes) = self.data_rlimit {
                let limit = libc::rlimit {
                    rlim_cur: bytes,
                    rlim_max: bytes,
                };
                if unsafe { libc::setrlimit(libc::RLIMIT_DATA, &limit) } != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            if let Some(nice) = self.nice {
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
/// forked child takes the forking thread's). Unreadable reads as the highest nice, 19, so the
/// fallback never asks the child to raise its priority, which would fail its start.
fn inherited_nice() -> i32 {
    nix::errno::Errno::clear();
    // SAFETY: getpriority takes plain integers and has no memory effects; errno was cleared just
    // above so a legitimate -1 is told apart from a failure.
    let nice = unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
    if nice == -1 && nix::errno::Errno::last_raw() != 0 {
        return 19;
    }
    nice
}

/// `SwapTotal` from `/proc/meminfo`, in bytes; `None` when unreadable.
fn swap_total_bytes() -> Option<u64> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|line| line.starts_with("SwapTotal:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    kib.checked_mul(1024)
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
        } = match enclosure.not_delegated() {
            None => self.apply_leaf(&enclosure, spec, &bound),
            Some(_) => LeafApplied {
                leaf: None,
                refused: BTreeMap::new(),
                notes: BTreeMap::new(),
                memory_max_held: false,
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
            .map(|name| Self::events(&enclosure, name))
            .unwrap_or_default();

        let started = launch(prepared);
        drop(join);
        let mut started = match started {
            Ok(started) => started,
            Err(error) => {
                if let Some(name) = &leaf {
                    Self::remove_leaf(&enclosure, name);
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
            },
        );
        started.enforcement = Some(enforcement);
        Ok(started)
    }

    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        if signal == libc::SIGKILL {
            if let Some(record) = lock(&self.running).get_mut(&pid) {
                record.ark_killed = true;
            }
        }
        self.native.signal(pid, signal)
    }

    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        self.native.stats(pid)
    }

    fn running_artifact_sha256(&self, pid: u32) -> Option<String> {
        self.native.running_artifact_sha256(pid)
    }

    fn settle(&self, pid: u32, class: ExitClass) -> Settled {
        let Some(record) = lock(&self.running).remove(&pid) else {
            return Settled {
                class,
                breach: None,
            };
        };
        let Some(leaf) = record.leaf else {
            return Settled {
                class,
                breach: None,
            };
        };
        let enclosure = lock(&self.enclosure);
        let after = Self::events(&enclosure, &leaf);
        let (class, breach) = classify_exit(
            class,
            &record.before,
            &after,
            record.memory_limit,
            &record.tier,
            record.ark_killed,
        );
        if !Self::remove_leaf(&enclosure, &leaf) {
            eprintln!(
                "ark: the leaf of {} was not removed: something still runs in it",
                record.name
            );
        }
        Settled { class, breach }
    }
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

    fn established(dir: &tempfile::TempDir, data: &Path) -> Enclosure {
        Enclosure::establish(
            Box::new(DirFs::fixture(dir.path().to_path_buf())),
            std::process::id(),
            &berth(data),
        )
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
    fn empty_leaves_of_a_previous_ark_of_this_berth_are_removed_and_others_counted() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let prefix = leaf_prefix(&berth(data.path()));
        let fixture = DirFs::fixture(dir.path().to_path_buf());
        fixture
            .mkdir(Path::new(&format!("{prefix}child-0")))
            .unwrap();
        fixture
            .mkdir(Path::new(&format!("{prefix}child-1")))
            .unwrap();
        fs::write(
            dir.path().join(format!("{prefix}child-1/cgroup.procs")),
            "777\n",
        )
        .unwrap();
        let enclosure = established(&dir, data.path());
        assert_eq!(enclosure.not_delegated(), None);
        assert!(!dir.path().join(format!("{prefix}child-0")).exists());
        assert!(dir.path().join(format!("{prefix}child-1")).exists());
        assert_eq!(enclosure.stale_left(), 1);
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
        let prefix = leaf_prefix(&berth(data.path()));
        let leaf = dir.path().join(format!("{prefix}child-0"));
        let read = |file: &str| fs::read_to_string(leaf.join(file)).unwrap();
        assert_eq!(read("memory.max"), (32 * MIB).to_string());
        assert_eq!(read("memory.high"), (31 * MIB).to_string());
        assert_eq!(read("memory.swap.max"), "0");
        assert_eq!(read("memory.oom.group"), "1");
        assert_eq!(read("pids.max"), "16");
        assert_eq!(read("cpu.weight"), "50");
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
        );
        let driver =
            BoundingDriver::with(enclosure, None, quiet_chain()).with_swap_total(Some(MIB));
        let quota = ProcessQuota {
            memory_max_bytes: Some(32 * MIB),
            ..ProcessQuota::default()
        };
        let prefix = leaf_prefix(&berth(data.path()));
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
        let leaf = dir.path().join(format!("{prefix}child-0"));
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
            })
        );
        assert_eq!(breach.high_events, 3);

        // ark sent the SIGKILL itself: the same counters are never the bound's kill.
        let started = driver
            .start(&spec(Some(quota)), &berth(data.path()))
            .unwrap();
        let _ = driver.signal(started.pid, libc::SIGKILL);
        let _ = crate::reaper::reap_with_rusage(started.pid);
        let leaf = dir.path().join(format!("{prefix}child-1"));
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
        let unbounded_driver = crate::unbounded::UnboundedDriver::default();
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
                    let target = inherited_nice().max(10);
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
                        (inherited_nice(), target),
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
            Applied::NotApplied {
                why: NotApplied::Inherited
            }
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
        let prefix = leaf_prefix(&berth(data.path()));
        assert!(!dir.path().join(format!("{prefix}child-0")).exists());
    }

    #[test]
    fn a_child_that_declares_nothing_starts_as_before() {
        let dir = own(&format!("{}\n", std::process::id()));
        let data = tempfile::tempdir().unwrap();
        let driver = BoundingDriver::with(established(&dir, data.path()), None, quiet_chain());
        let started = driver.start(&spec(None), &berth(data.path())).unwrap();
        assert_eq!(started.enforcement, None);
        let prefix = leaf_prefix(&berth(data.path()));
        assert!(!dir.path().join(format!("{prefix}child-0")).exists());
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
        let enclosure = Enclosure::sense(&chain, &berth(data.path()));
        assert_eq!(enclosure.not_delegated(), Some(NoLeaf::AtNamespaceRoot));
        chain.cgroup = CgroupState::V1Only;
        let enclosure = Enclosure::sense(&chain, &berth(data.path()));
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
}
