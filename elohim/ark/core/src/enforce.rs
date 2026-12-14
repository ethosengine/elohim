//! Enforcement with an honest tier: the pure half.
//!
//! The bounding driver in `ark-supervisor` (feature `enforce`, module `enforce`) puts a child
//! that declares a bound into its own cgroup leaf, or falls back to rlimit and nice, and then
//! says how strongly the bound held. Every decision it takes is made here, from what it reports:
//!
//! - [`child_bound`]: which figures bound one child, read from its [`ProcessQuota`] and the
//!   envelope's [`ResourceQuota`]. A figure nobody declared is absent and is never written.
//! - [`plan_writes`]: the ordered list of cgroup files and values for a bound.
//! - [`fallback`] and [`outer_for`]: what applies to one resource when no leaf holds it.
//! - [`decide_tier`]: the tier computed from what was achieved, resource by resource. It is the
//!   lowest tier any declared resource reached, so it never says more than happened.
//! - [`classify_exit`]: whether an exit coincides with a breach the leaf's event counters saw.
//!
//! Nothing here performs I/O, and nothing here names a cgroup path: every record that leaves
//! this module says kind, enforcer and tier, because the passport and the death witness that
//! carry them are serialized and content-addressed.

use serde::{Deserialize, Serialize};

use crate::{
    exit::ExitClass,
    limits::{Enforcer, Level, LimitChain},
    manifest::{ProcessQuota, RuntimeEnvelope},
    passport::EffectiveTier,
};

/// The period `cpu.max` is written over, in microseconds (the kernel's default).
pub const CPU_PERIOD_US: u64 = 100_000;

/// The smallest `cpu.max` quota the kernel accepts, in microseconds.
const CPU_MIN_QUOTA_US: u64 = 1_000;

/// The cgroup `cpu.weight` the kernel gives a level nobody configured; one core's share maps here.
const DEFAULT_CPU_WEIGHT: u32 = 100;

/// A resource a child's bound can name.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum BoundResource {
    /// Memory, in bytes.
    Memory,
    /// A processor share (`cpu.weight`, or nice): proportional under contention, never a ceiling.
    CpuShare,
    /// A hard processor ceiling (`cpu.max`), in thousandths of a core.
    CpuCeiling,
    /// Process count.
    Pids,
    /// A resource this reader does not know (written by a newer ark). Read, never written or
    /// planned: nothing is declared, bounded or held for it here.
    #[serde(other)]
    Unknown,
}

/// The figures that bound one child. Built by [`child_bound`]; a `None` was not declared.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChildBound {
    /// Memory ceiling in bytes.
    pub memory_bytes: Option<u64>,
    /// Processor share in thousandths of a core (proportional, not a ceiling).
    pub cpu_share_millis: Option<u32>,
    /// Hard processor ceiling in thousandths of a core.
    pub cpu_max_millis: Option<u32>,
    /// Process-count ceiling.
    pub pids: Option<u32>,
    /// Whether an out-of-memory kill takes the child's whole tree (default true).
    pub oom_group: bool,
    /// The lowest tier the child may start at; `None` runs it at whatever tier is achieved.
    pub require: Option<EffectiveTier>,
}

impl ChildBound {
    /// Whether any figure is declared. A child that declares none is started as before, with no
    /// leaf, no rlimit and tier `None`.
    pub fn declares_anything(&self) -> bool {
        self.memory_bytes.is_some()
            || self.cpu_share_millis.is_some()
            || self.cpu_max_millis.is_some()
            || self.pids.is_some()
    }

    /// The resources this bound names, in a fixed order.
    pub fn resources(&self) -> Vec<BoundResource> {
        let mut out = Vec::with_capacity(3);
        if self.memory_bytes.is_some() {
            out.push(BoundResource::Memory);
        }
        if self.cpu_share_millis.is_some() {
            out.push(BoundResource::CpuShare);
        }
        if self.cpu_max_millis.is_some() {
            out.push(BoundResource::CpuCeiling);
        }
        if self.pids.is_some() {
            out.push(BoundResource::Pids);
        }
        out
    }

    /// The declared figure for a resource, as one number for the record: bytes, the share or
    /// the ceiling in thousandths of a core, or a process count.
    pub fn declared(&self, resource: BoundResource) -> u64 {
        match resource {
            BoundResource::Memory => self.memory_bytes.unwrap_or_default(),
            BoundResource::CpuShare => u64::from(self.cpu_share_millis.unwrap_or_default()),
            BoundResource::CpuCeiling => u64::from(self.cpu_max_millis.unwrap_or_default()),
            BoundResource::Pids => u64::from(self.pids.unwrap_or_default()),
            BoundResource::Unknown => 0,
        }
    }
}

/// The bound one child runs under.
///
/// Each figure is the child's own declaration where it made one, capped by the envelope's
/// [`ResourceQuota`] (`envelope.bound`): no single child may exceed what the whole envelope
/// consented to. The envelope figure is applied per child, not to the sum of the children; a
/// level that bounds the sum is not built here. `cpu_share_millis` comes from the child alone,
/// because a share is not a ceiling.
///
/// [`ResourceQuota`]: crate::manifest::ResourceQuota
pub fn child_bound(envelope: Option<&RuntimeEnvelope>, quota: Option<&ProcessQuota>) -> ChildBound {
    let bound = envelope.map(|envelope| &envelope.bound);
    ChildBound {
        memory_bytes: tightest(
            quota.and_then(|quota| quota.memory_max_bytes),
            bound.and_then(|bound| bound.memory_bytes),
        ),
        cpu_share_millis: quota.and_then(|quota| quota.cpu_share_millis),
        cpu_max_millis: tightest(
            quota.and_then(|quota| quota.cpu_max_millis),
            bound.and_then(|bound| bound.cpu_millis),
        ),
        pids: tightest(
            quota.and_then(|quota| quota.pids_max),
            bound.and_then(|bound| bound.pids),
        ),
        oom_group: quota.and_then(|quota| quota.oom_group).unwrap_or(true),
        require: quota.and_then(|quota| quota.require_tier.clone()),
    }
}

fn tightest<T: Ord>(a: Option<T>, b: Option<T>) -> Option<T> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// One cgroup-v2 file the driver writes in a child's leaf.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CgroupKnob {
    /// `memory.high`: the throttle point, below `memory.max`.
    MemoryHigh,
    /// `memory.max`: the hard memory ceiling.
    MemoryMax,
    /// `memory.swap.max`: written 0 so the bound cannot be escaped into swap.
    MemorySwapMax,
    /// `memory.oom.group`: 1 makes an out-of-memory kill take the whole leaf.
    MemoryOomGroup,
    /// `pids.max`.
    PidsMax,
    /// `cpu.weight`: the proportional share.
    CpuWeight,
    /// `cpu.max`: the hard ceiling, quota over period.
    CpuMax,
    /// A knob this reader does not know (written by a newer ark). Read, never planned or
    /// written.
    #[serde(other)]
    Unknown,
}

impl CgroupKnob {
    /// The file name inside a leaf.
    pub fn file(self) -> &'static str {
        match self {
            Self::MemoryHigh => "memory.high",
            Self::MemoryMax => "memory.max",
            Self::MemorySwapMax => "memory.swap.max",
            Self::MemoryOomGroup => "memory.oom.group",
            Self::PidsMax => "pids.max",
            Self::CpuWeight => "cpu.weight",
            Self::CpuMax => "cpu.max",
            // Never planned, so never opened: an empty name names no file in a leaf.
            Self::Unknown => "",
        }
    }

    /// The resource this knob bounds.
    pub fn resource(self) -> BoundResource {
        match self {
            Self::MemoryHigh | Self::MemoryMax | Self::MemorySwapMax | Self::MemoryOomGroup => {
                BoundResource::Memory
            }
            Self::PidsMax => BoundResource::Pids,
            Self::CpuWeight => BoundResource::CpuShare,
            Self::CpuMax => BoundResource::CpuCeiling,
            Self::Unknown => BoundResource::Unknown,
        }
    }

    /// The cgroup controller that must be enabled for the knob to exist.
    pub fn controller(self) -> &'static str {
        match self.resource() {
            BoundResource::Memory => "memory",
            BoundResource::CpuShare | BoundResource::CpuCeiling => "cpu",
            BoundResource::Pids => "pids",
            BoundResource::Unknown => "",
        }
    }
}

/// One planned write: a knob and the exact text written, which is also the text expected back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnobWrite {
    /// The file.
    pub knob: CgroupKnob,
    /// The value written, already in the form the kernel prints it.
    pub value: String,
}

/// A declared figure the kernel cannot express. It is refused with this reason, never raised to
/// the nearest figure the kernel accepts: raising it would bound the child more loosely than it
/// asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unexpressible {
    /// The resource.
    pub resource: BoundResource,
    /// The figure declared.
    pub declared: u64,
    /// The smallest figure the kernel accepts, in the same unit.
    pub minimum: u64,
}

impl std::fmt::Display for Unexpressible {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let unit = match self.resource {
            BoundResource::Memory => "bytes (one page)",
            BoundResource::CpuShare | BoundResource::CpuCeiling => "thousandths of a core",
            BoundResource::Pids => "processes",
            BoundResource::Unknown => "of an unknown unit",
        };
        write!(
            f,
            "{:?} {} is below the smallest figure the kernel can hold, {} {unit}",
            self.resource, self.declared, self.minimum
        )
    }
}

/// The smallest hard cpu ceiling the kernel accepts, in thousandths of a core
/// (`CPU_MIN_QUOTA_US` over `CPU_PERIOD_US`).
pub const CPU_CEILING_MIN_MILLIS: u32 = (CPU_MIN_QUOTA_US * 1000 / CPU_PERIOD_US) as u32;

/// The first declared figure the kernel cannot express: memory below one page, or a cpu ceiling
/// below the minimum quota. `None` when every figure can be held as declared (rounded down).
pub fn unexpressible(bound: &ChildBound, page_bytes: u64) -> Option<Unexpressible> {
    let page = page_bytes.max(1);
    if let Some(memory) = bound.memory_bytes.filter(|memory| *memory < page) {
        return Some(Unexpressible {
            resource: BoundResource::Memory,
            declared: memory,
            minimum: page,
        });
    }
    bound
        .cpu_max_millis
        .filter(|ceiling| *ceiling < CPU_CEILING_MIN_MILLIS)
        .map(|ceiling| Unexpressible {
            resource: BoundResource::CpuCeiling,
            declared: u64::from(ceiling),
            minimum: u64::from(CPU_CEILING_MIN_MILLIS),
        })
}

/// The ordered writes for a bound, or the figure the kernel cannot express ([`unexpressible`]).
///
/// Order: `memory.high` (31/32 of the ceiling: reclaim starts just before the kill), `memory.max`,
/// `memory.swap.max` 0, `memory.oom.group`, `pids.max`, `cpu.weight`, and `cpu.max` only when a
/// hard figure is declared. Byte figures are rounded DOWN to `page_bytes`, the form the kernel
/// stores and prints, so a read-back compares equal and the written bound is never looser than
/// the declared one. A resource not declared contributes no write.
///
/// # Errors
///
/// [`Unexpressible`] for memory below one page or a cpu ceiling below the minimum quota.
pub fn plan_writes(bound: &ChildBound, page_bytes: u64) -> Result<Vec<KnobWrite>, Unexpressible> {
    if let Some(why) = unexpressible(bound, page_bytes) {
        return Err(why);
    }
    let page = page_bytes.max(1);
    let mut out = Vec::new();
    let write = |knob, value: String| KnobWrite { knob, value };
    if let Some(memory) = bound.memory_bytes {
        let max = memory / page * page;
        // Close under the ceiling, not far under it. With swap closed, memory the child holds
        // cannot be reclaimed, so a wide gap leaves a child over `memory.high` throttled
        // indefinitely short of `memory.max` (measured on the Thinkpad: a 48 MiB read under a
        // 7/8 high stalled in `mem_cgroup_handle_over_high` for 30 s and was never killed).
        // A thin gap keeps the throttle penalty small, so the child reaches the ceiling and the
        // kill is prompt and counted.
        let high = ((max - max / 32) / page * page).max(page);
        out.push(write(CgroupKnob::MemoryHigh, high.to_string()));
        out.push(write(CgroupKnob::MemoryMax, max.to_string()));
        out.push(write(CgroupKnob::MemorySwapMax, "0".to_string()));
        out.push(write(
            CgroupKnob::MemoryOomGroup,
            if bound.oom_group { "1" } else { "0" }.to_string(),
        ));
    }
    if let Some(pids) = bound.pids {
        out.push(write(CgroupKnob::PidsMax, pids.to_string()));
    }
    if let Some(share) = bound.cpu_share_millis {
        out.push(write(
            CgroupKnob::CpuWeight,
            weight_from_millis(share).to_string(),
        ));
    }
    if let Some(ceiling) = bound.cpu_max_millis {
        let quota = u64::from(ceiling) * CPU_PERIOD_US / 1000;
        out.push(write(
            CgroupKnob::CpuMax,
            format!("{quota} {CPU_PERIOD_US}"),
        ));
    }
    Ok(out)
}

/// The memory ceiling a plan writes, when it writes one: what a breach names as the limit.
pub fn planned_memory_max(plan: &[KnobWrite]) -> Option<u64> {
    plan.iter()
        .find(|write| write.knob == CgroupKnob::MemoryMax)
        .and_then(|write| write.value.parse().ok())
}

/// Whether a read-back says what was written. Whitespace around the kernel's text is ignored.
pub fn read_back_matches(write: &KnobWrite, read: &str) -> bool {
    read.trim() == write.value
}

/// A share in thousandths of a core as a `cpu.weight`: one core is the kernel default of 100.
/// A share can only lower a child's weight, never raise it above the default: a child declaring
/// many cores would otherwise outweigh ark and every unbounded sibling (each at the default),
/// while its record read Enforced.
pub fn weight_from_millis(millis: u32) -> u32 {
    (millis / 10).clamp(1, DEFAULT_CPU_WEIGHT)
}

/// The kernel's nice-to-weight table (`sched_prio_to_weight`), nice -20 first.
const NICE_WEIGHTS: [u32; 40] = [
    88761, 71755, 56483, 46273, 36291, 29154, 23254, 18705, 14949, 11916, 9548, 7620, 6100, 4904,
    3906, 3121, 2501, 1991, 1586, 1277, 1024, 820, 655, 526, 423, 335, 272, 215, 172, 137, 110, 87,
    70, 56, 45, 36, 29, 23, 18, 15,
];

/// The nice value whose kernel CPU weight is closest to a share's `cpu.weight`, never below 0:
/// an unprivileged process can lower its priority and cannot raise it, and a share above one
/// core restricts nothing, so it is applied as nice 0.
pub fn nice_from_millis(millis: u32) -> i32 {
    let kernel_weight =
        u64::from(weight_from_millis(millis)) * 1024 / u64::from(DEFAULT_CPU_WEIGHT);
    let mut best = 0usize;
    let mut best_gap = u64::MAX;
    for (index, weight) in NICE_WEIGHTS.iter().enumerate() {
        let gap = u64::from(*weight).abs_diff(kernel_weight);
        if gap < best_gap {
            best = index;
            best_gap = gap;
        }
    }
    (best as i32 - 20).max(0)
}

/// Who enforces a limit that holds over the whole group a child runs in, from outside.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OuterEnforcer {
    /// A cluster agent (a workload or container level it manages).
    ClusterAgent,
    /// A container runtime outside any cluster.
    ContainerRuntime,
    /// The service manager (a slice, scope or service).
    ServiceManager,
}

/// Why a resource is not applied at all.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotApplied {
    /// The process-count rlimit counts every process of the user, not the child's: it would
    /// refuse the child's first fork on a busy account, so it is not used as a child bound.
    ProcessRlimitIsPerUser,
    /// No rlimit expresses a processor ceiling per second (`RLIMIT_CPU` is total seconds).
    NoRlimitForCpuCeiling,
    /// This platform has no cgroups, and the driver applies no fallback there.
    NoCgroupOnThisPlatform,
    /// The nice the child would inherit could not be read, so nothing can be said to hold the
    /// share and none is applied (a nice ark cannot read might be lower than the one it asks).
    NiceUnreadable,
    /// The share is at or above the default weight: it maps to the default priority, and ark
    /// runs at the default or higher, so no nice holds anything below what any process gets.
    ShareAtOrAboveDefaultWeight,
    /// The driver that started the child bounds nothing (the native driver).
    NoBoundingDriver,
    /// The operator declined enforcement for this ark (`ARK_ENFORCEMENT=off`): the child was
    /// started as the native driver starts it, and nothing holds its bound.
    DeclinedByOperator,
    /// The child's own leaf held this resource at start and stopped holding it while the child
    /// ran (a knob that could not be put back, the leaf gone, or the child seen outside it; the
    /// resource's `leaf_refused` says which). Nothing replaces it: no rlimit or nice can be
    /// applied to a process after it started.
    LostWhileRunning,
    /// The child's own leaf held this resource at start, but a writer kept changing its knob:
    /// ark put it back on [`crate::drift::CONTESTED_TICKS`] consecutive looks, so the bound was
    /// mostly not in force and is no longer counted as held (the resource's `leaf_refused` names
    /// the knob).
    Contested,
    /// A reason this reader does not know (written by a newer ark). Read, never written: a
    /// record from a newer ark stays readable instead of failing whole.
    #[serde(other)]
    Unknown,
}

/// How one declared resource is held.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", tag = "by")]
pub enum Applied {
    /// Written and read back in the child's own leaf, which the child joined before it ran.
    Leaf,
    /// The data-segment rlimit (`RLIMIT_DATA`): private writable memory, not resident memory.
    Rlimit,
    /// A nice value derived from the share.
    Nice {
        /// The nice value applied.
        value: i32,
    },
    /// Nothing applied: the nice the child inherits from ark, read before the start, is above
    /// the default priority and at least the one the share maps to, so it holds the share.
    Inherited {
        /// The inherited nice value that holds it.
        value: i32,
    },
    /// Not the child's own bound: a limit over the whole group, held by an outer enforcer.
    Outer {
        /// Who holds it.
        enforcer: OuterEnforcer,
    },
    /// Nothing holds it.
    NotApplied {
        /// Why.
        why: NotApplied,
    },
    /// A way this reader does not know (written by a newer ark). Read, never written; it reads as
    /// tier None, never as a better tier than this reader can confirm.
    #[serde(other)]
    Unknown,
}

impl Applied {
    /// The tier this way of holding a resource reaches. A share held by the inherited nice is
    /// Bounded: ark applied nothing, and the child's priority is nevertheless no higher than the
    /// share asks.
    pub fn tier(&self) -> EffectiveTier {
        match self {
            Self::Leaf => EffectiveTier::Enforced,
            Self::Rlimit | Self::Nice { .. } | Self::Inherited { .. } => EffectiveTier::Bounded,
            Self::Outer { .. } => EffectiveTier::Delegated,
            Self::NotApplied { .. } | Self::Unknown => EffectiveTier::None,
        }
    }
}

/// A knob that held without a write, and why.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KnobNote {
    /// `memory.swap.max` does not exist in the leaf and the machine has no swap (`SwapTotal` 0,
    /// as the reader observed): nothing can be swapped, so the swap knob is satisfied.
    SwapKnobAbsentNoSwap,
}

/// Whether an absent `memory.swap.max` still closes swap: only when the machine has none.
/// Unknown swap is not none.
pub fn swap_knob_satisfied(knob_absent: bool, swap_total_bytes: Option<u64>) -> bool {
    knob_absent && swap_total_bytes == Some(0)
}

/// Why no leaf was made for the child, or why a leaf knob did not hold. Kinds only: a reason
/// never carries a path.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum NoLeaf {
    /// No cgroup-v2 level of this process was seen.
    NoCgroupV2,
    /// This process sits at the root of its cgroup namespace (a container's root, or the host's),
    /// where no leaf of its own can be made beside it.
    AtNamespaceRoot,
    /// This process may not write its own cgroup (it was not delegated).
    NotWritable,
    /// The cgroup holds processes the envelope did not start, so it is not the envelope's to
    /// reorganise. How many is not recorded: a host's process count is not the record's to carry.
    Shared,
    /// The cgroup has child cgroups the envelope did not make (how many is not recorded).
    ForeignChildren,
    /// The cgroup is not a domain cgroup (threaded), so it cannot hold domain controllers.
    NotDomain,
    /// The envelope could not move itself into its own leaf.
    SelfMoveFailed,
    /// The caller did not prove it holds this berth's exclusive lock, so no cgroup was touched:
    /// two arks of one berth must never reorganise the same cgroup.
    NoBerthLock,
    /// The controllers could not be enabled for the envelope's leaves.
    EnableFailed,
    /// A controller this child needs is not available to the envelope's leaves.
    ControllerMissing {
        /// The resource whose controller is missing.
        resource: BoundResource,
    },
    /// The child's leaf could not be created.
    LeafCreateFailed,
    /// A knob was refused on write, or read back a different value.
    KnobRefused {
        /// The knob.
        knob: CgroupKnob,
    },
    /// The child's leaf no longer existed while the child ran.
    LeafGone,
    /// The child was seen outside its leaf while it ran.
    LeftLeaf,
    /// A knob had to be put back on [`crate::drift::CONTESTED_TICKS`] consecutive looks while
    /// the child ran: something keeps changing it.
    KnobContested {
        /// The knob.
        knob: CgroupKnob,
    },
    /// A reason this reader does not know (written by a newer ark). Read, never written: a
    /// record from a newer ark stays readable instead of failing whole.
    #[serde(other)]
    Unknown,
}

/// How one declared resource of a child is held.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct ResourceEnforcement {
    /// The resource.
    pub resource: BoundResource,
    /// The declared figure ([`ChildBound::declared`]).
    pub declared: u64,
    /// How it is held.
    pub applied: Applied,
    /// When the child has a leaf and this resource is nevertheless not held there, why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_refused: Option<NoLeaf>,
    /// Knobs of this resource that held without a write ([`KnobNote`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<KnobNote>,
    /// For a share held in the leaf, the `cpu.weight` written there ([`weight_from_millis`]):
    /// never above the default weight, whatever the share declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_weight: Option<u32>,
}

/// What the envelope achieved for one child: the tier and, per declared resource, how it holds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct Enforcement {
    /// The tier achieved: the lowest any declared resource reached ([`decide_tier`]).
    pub tier: EffectiveTier,
    /// What the tier holds against, orthogonal to it ([`Confinement`]).
    #[serde(default)]
    pub confinement: Confinement,
    /// Every declared resource.
    pub resources: Vec<ResourceEnforcement>,
    /// Whether the child is in a leaf of its own.
    pub leaf: bool,
    /// When it is not, why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_leaf: Option<NoLeaf>,
    /// When the child required a tier this one does not meet at its start: the requirement. A
    /// start-time fact only: such a child is not started by a driver that refuses it; where a
    /// driver started it anyway, the supervisor's re-check kills it and
    /// [`Enforcement::started_then_killed`] says it ran. A tier lost while running is
    /// [`Enforcement::withdrawn`], never this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused_below: Option<EffectiveTier>,
    /// The child refused below its requirement had already been started (a driver that did not
    /// refuse it, caught by the supervisor's re-check) and was killed.
    #[serde(default, skip_serializing_if = "is_false")]
    pub started_then_killed: bool,
    /// The child met its required tier at start, lost it while running, and was withdrawn.
    /// Absent from a record that was never withdrawn, so such a record keeps its address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn: Option<Withdrawal>,
}

/// A running child withdrawn because the tier it required no longer holds: tiers and a reason,
/// never a path.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct Withdrawal {
    /// The tier the child required.
    pub required: EffectiveTier,
    /// The tier it held when withdrawn.
    pub held: EffectiveTier,
    /// Why the bound was lowered.
    pub why: NoLeaf,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// What a tier holds against. Orthogonal to [`EffectiveTier`]: the tier says how strongly a
/// resource is bounded; confinement says against whom.
///
/// - [`Confinement::Cooperative`]: the bound holds against a child that does not try to leave
///   it. The child runs as ark's own uid and sees the cgroup tree; it can write its own leaf's
///   files where the kernel lets the leaf's owner, and work it starts through the service
///   manager or a container runtime (a transient scope, a rootless container, a bus-activated
///   service) is placed by that manager, outside the leaf, and is not bounded by it. Everything
///   ark's bounding driver produces is cooperative.
/// - [`Confinement::Isolated`]: the bound also holds against a child that tries to leave it.
///   Nothing produces it yet. It needs the child under a different uid, or in a user namespace
///   plus a cgroup namespace rooted at its leaf with the tree above hidden; a default process
///   bound; and a private, size-capped tmpfs for its scratch.
///
/// A guest (code ark runs on someone else's behalf, which it does not trust to cooperate) is
/// admitted only at [`EffectiveTier::Enforced`] AND [`Confinement::Isolated`]
/// ([`Enforcement::admits_guest`]).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Confinement {
    /// Holds against a child that does not try to leave its bound.
    #[default]
    Cooperative,
    /// Holds against a child that tries to leave its bound.
    Isolated,
    /// A confinement this build does not know (a newer writer's): read as the lowest.
    #[serde(other)]
    Unknown,
}

/// A way a running child's bound changed after it was set, noticed when the child is settled.
/// Kinds only: no figure, no path.
///
/// Under [`Confinement::Cooperative`] drift shows what happened in the leaf. It cannot prove the
/// child stayed within its bound when none is recorded, and cannot be attributed to the child when
/// one is: any process of the same user can write the knobs or move processes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Drift {
    /// A knob written at start reads back differently at settle.
    KnobChanged {
        /// The knob.
        knob: CgroupKnob,
    },
    /// The child was last seen outside its leaf.
    LeftLeaf,
    /// The leaf no longer exists at settle.
    LeafGone,
    /// The leaf's `memory.peak` is above its planned `memory.max` by more than
    /// [`PEAK_TOLERANCE_PAGES`] pages: the bound was exceeded while the child ran, even if the knob
    /// reads as written at settle ([`peak_over_bound`]).
    ///
    /// The kernel itself charges past the limit for a task that is being killed and for
    /// allocations that may not fail, so a small overshoot beside a quota kill is expected and is
    /// not recorded.
    PeakOverBound,
}

/// The one tolerance, in pages, between a leaf's `memory.peak` and its planned `memory.max`, used
/// in both directions: a kill is the bound's when the peak came within this many pages below the
/// limit, and a peak is [`Drift::PeakOverBound`] only past this many pages above it. Eight pages
/// is order 3, the allocation size above which the memory controller does not kill.
pub const PEAK_TOLERANCE_PAGES: u64 = 8;

/// Whether a leaf's `memory.peak` exceeded its planned `memory.max` by more than
/// [`PEAK_TOLERANCE_PAGES`] pages of `page` bytes: the [`Drift::PeakOverBound`] rule.
pub fn peak_over_bound(limit: u64, peak: u64, page: u64) -> bool {
    peak > limit.saturating_add(page.saturating_mul(PEAK_TOLERANCE_PAGES))
}

/// A tier in the lowercase a summary prints it in, as the confinement is printed.
fn tier_word(tier: &EffectiveTier) -> &'static str {
    match tier {
        EffectiveTier::Enforced => "enforced",
        EffectiveTier::Bounded => "bounded",
        EffectiveTier::Delegated => "delegated",
        EffectiveTier::Intrinsic => "intrinsic",
        EffectiveTier::None => "none",
        EffectiveTier::Unknown => "unknown",
    }
}

impl Enforcement {
    /// Whether a guest may run under this enforcement: only Enforced and Isolated together.
    pub fn admits_guest(&self) -> bool {
        self.tier == EffectiveTier::Enforced && self.confinement == Confinement::Isolated
    }

    /// One line for what ark prints: the tier and how each resource holds. Never a path.
    pub fn summary(&self) -> String {
        let confinement = match self.confinement {
            Confinement::Cooperative => "cooperative",
            Confinement::Isolated => "isolated",
            Confinement::Unknown => "unknown",
        };
        let mut parts = Vec::new();
        for resource in &self.resources {
            let how = match &resource.applied {
                Applied::Leaf => match resource.cpu_weight {
                    Some(weight) => {
                        format!("in its own leaf at cpu.weight {weight} ({confinement})")
                    }
                    None => format!("in its own leaf ({confinement})"),
                },
                Applied::Rlimit => {
                    "by the data rlimit (per process, private data only)".to_string()
                }
                Applied::Nice { value } => format!("by nice {value}"),
                Applied::Inherited { value } => format!("by the inherited nice {value}"),
                Applied::Outer { enforcer } => {
                    format!("not its own: an outer limit held by {enforcer:?}")
                }
                Applied::NotApplied { why } => format!("not applied ({why:?})"),
                Applied::Unknown => "held in a way this reader does not know".to_string(),
            };
            let kind = if resource.resource == BoundResource::CpuShare {
                " (a share, not a ceiling)"
            } else {
                ""
            };
            parts.push(format!(
                "{:?} {}{kind} {how}",
                resource.resource, resource.declared
            ));
        }
        let mut line = format!("tier {}: {}", tier_word(&self.tier), parts.join(", "));
        if let Some(why) = &self.no_leaf {
            line.push_str(&format!("; no leaf: {why:?}"));
        }
        if let Some(required) = &self.refused_below {
            line.push_str(&format!("; refused: requires {}", tier_word(required)));
        }
        if let Some(withdrawal) = &self.withdrawn {
            line.push_str(&format!(
                "; withdrawn: requires {}, held {} after {:?}",
                tier_word(&withdrawal.required),
                tier_word(&withdrawal.held),
                withdrawal.why
            ));
        }
        line
    }
}

/// What a driver that bounds nothing achieved for a bound: every declared resource not applied,
/// for `why`, and tier `None`. A child that declares nothing gets an empty record at `None`.
pub fn unbounded(bound: &ChildBound, why: NotApplied) -> Enforcement {
    Enforcement {
        tier: EffectiveTier::None,
        resources: bound
            .resources()
            .into_iter()
            .map(|resource| ResourceEnforcement {
                resource,
                declared: bound.declared(resource),
                applied: Applied::NotApplied { why },
                leaf_refused: None,
                notes: Vec::new(),
                cpu_weight: None,
            })
            .collect(),
        leaf: false,
        no_leaf: None,
        refused_below: None,
        started_then_killed: false,
        withdrawn: None,
        confinement: Confinement::Cooperative,
    }
}

/// The rank of a tier on the ladder placement already uses, weakest first:
/// None < Intrinsic < Delegated < Bounded < Enforced. An unknown tier ranks with None, the
/// lowest.
pub fn tier_rank(tier: &EffectiveTier) -> u8 {
    match tier {
        EffectiveTier::None | EffectiveTier::Unknown => 0,
        EffectiveTier::Intrinsic => 1,
        EffectiveTier::Delegated => 2,
        EffectiveTier::Bounded => 3,
        EffectiveTier::Enforced => 4,
    }
}

/// Whether an achieved tier meets a required one. A required tier this build does not know
/// ([`EffectiveTier::Unknown`]) is never met, whatever was achieved and whatever path built the
/// requirement: Unknown is the lowest rung only on the achieved side, where it ranks with None.
pub fn meets(achieved: &EffectiveTier, required: &EffectiveTier) -> bool {
    *required != EffectiveTier::Unknown && tier_rank(achieved) >= tier_rank(required)
}

/// The tier achieved: the lowest tier any declared resource reached; `None` when none is declared.
pub fn decide_tier(resources: &[ResourceEnforcement]) -> EffectiveTier {
    resources
        .iter()
        .map(|resource| resource.applied.tier())
        .min_by_key(tier_rank)
        .unwrap_or(EffectiveTier::None)
}

/// What holds a resource when no leaf of the child's own does.
///
/// - Memory falls to the data rlimit (Bounded). It is a per-process ceiling on private data
///   (heap, private writable mappings): it does not cover the child's descendants as a tree,
///   shared memory, tmpfs, or page cache, and a process may exceed it in resident memory.
/// - A share falls to nice, by `inherited_nice`, the nice the child inherits from the forking
///   thread (`None` when it could not be read): an unprivileged process can lower its priority,
///   never raise it.
///   - Unreadable: nothing holds it ([`NotApplied::NiceUnreadable`], None).
///   - Inherited above the default priority (0) and at least the nice the share maps to: the
///     inherited nice holds it, and nothing is applied ([`Applied::Inherited`], Bounded).
///   - Otherwise a target above the inherited nice is applied ([`Applied::Nice`], Bounded).
///   - Otherwise the target is the default priority and ark runs at the default or higher, so
///     nothing holds it ([`NotApplied::ShareAtOrAboveDefaultWeight`], None).
/// - A hard processor ceiling and a process count have no per-child rlimit, so they are held
///   only by an outer enforcer, if one governs, and otherwise not at all.
pub fn fallback(
    resource: BoundResource,
    bound: &ChildBound,
    outer: Option<OuterEnforcer>,
    inherited_nice: Option<i32>,
) -> Applied {
    let outer_or = |why| match outer {
        Some(enforcer) => Applied::Outer { enforcer },
        None => Applied::NotApplied { why },
    };
    match resource {
        BoundResource::Memory => Applied::Rlimit,
        BoundResource::CpuShare => {
            let target = nice_from_millis(bound.cpu_share_millis.unwrap_or(1000));
            match inherited_nice {
                None => Applied::NotApplied {
                    why: NotApplied::NiceUnreadable,
                },
                Some(value) if value > 0 && value >= target => Applied::Inherited { value },
                Some(value) if target > value && target > 0 => Applied::Nice { value: target },
                Some(_) => Applied::NotApplied {
                    why: NotApplied::ShareAtOrAboveDefaultWeight,
                },
            }
        }
        BoundResource::CpuCeiling => outer_or(NotApplied::NoRlimitForCpuCeiling),
        BoundResource::Pids => outer_or(NotApplied::ProcessRlimitIsPerUser),
        BoundResource::Unknown => Applied::NotApplied {
            why: NotApplied::Unknown,
        },
    }
}

/// The outer enforcer holding a limit on `resource` over this process's group: the governing
/// level is a boundary this process may not write, enforced by a cluster agent, a container
/// runtime or the service manager. The machine's own total is not a group limit.
pub fn outer_for(chain: &LimitChain, resource: BoundResource) -> Option<OuterEnforcer> {
    let governing = &chain.governing;
    let (at, enforcer) = match resource {
        BoundResource::Memory => governing.memory.map(|g| (g.at, g.enforcer))?,
        // A share is proportional: no outer level holds it.
        BoundResource::CpuShare => return None,
        BoundResource::CpuCeiling => governing.cpu_millis.map(|g| (g.at, g.enforcer))?,
        BoundResource::Pids => governing.pids.map(|g| (g.at, g.enforcer))?,
        BoundResource::Unknown => return None,
    };
    let Level::Boundary(index) = at else {
        return None;
    };
    if chain.boundaries.get(index)?.writable == Some(true) {
        return None;
    }
    match enforcer {
        Enforcer::ClusterAgent => Some(OuterEnforcer::ClusterAgent),
        Enforcer::ContainerRuntime => Some(OuterEnforcer::ContainerRuntime),
        Enforcer::ServiceManager => Some(OuterEnforcer::ServiceManager),
        Enforcer::Machine | Enforcer::Envelope | Enforcer::Unknown => None,
    }
}

/// A leaf's event counters, as read; `None` is unreadable, never zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeafEvents {
    /// `memory.events` `oom_kill`: processes in the leaf killed by an out-of-memory killer, whichever
    /// cgroup's limit invoked it.
    pub oom_kill: Option<u64>,
    /// `memory.events` `oom_group_kill`: group kills of the leaf.
    pub oom_group_kill: Option<u64>,
    /// `memory.events` `oom`: out-of-memory events in the leaf or below it. A leaf has no cgroups
    /// below it unless its child made some, so this is the weaker stand-in for the local count.
    pub oom: Option<u64>,
    /// `memory.events` `high`: times the leaf was throttled over `memory.high`.
    pub high: Option<u64>,
    /// `memory.events.local` `oom`: out-of-memory events raised by THIS leaf's own limit. An outer
    /// limit's out-of-memory event is counted at the outer level and its ancestors, never here.
    pub local_oom: Option<u64>,
    /// `pids.events` `max`: forks refused at `pids.max`.
    pub pids_max: Option<u64>,
    /// `memory.peak`: the most memory the leaf held at once, in bytes. `None` where the file does
    /// not exist (kernels before 5.19) or could not be read, never zero.
    pub peak: Option<u64>,
}

/// Parse a flat-keyed cgroup events file (`key value` per line) for one key.
pub fn event_count(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        (fields.next() == Some(key))
            .then(|| fields.next()?.parse().ok())
            .flatten()
    })
}

/// A child killed for exceeding its bound.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct QuotaKill {
    /// The resource exceeded.
    pub resource: BoundResource,
    /// The limit written in the child's leaf.
    pub limit: u64,
    /// The tier the child ran at.
    pub tier: EffectiveTier,
    /// Which processes the kill is known to have taken.
    #[serde(default, skip_serializing_if = "KillScope::is_leaf")]
    pub scope: KillScope,
}

/// Which processes a quota kill is known to have taken.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KillScope {
    /// The leaf as a unit (`memory.oom.group`, its group-kill count moved): the child with it.
    #[default]
    Leaf,
    /// A process of the leaf. Without a group kill the counters cannot say which process the
    /// killer chose, so the kill is not attributed to the child (whose class is left as it died).
    AProcessOfTheLeaf,
}

impl KillScope {
    fn is_leaf(&self) -> bool {
        *self == Self::Leaf
    }
}

/// Why a kill the leaf's own limit raised was not promoted to a [`QuotaKill`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotPromoted {
    /// The leaf's `memory.peak` was read and never came within [`PEAK_TOLERANCE_PAGES`] pages of
    /// its planned `memory.max`: the leaf never reached its declared bound, so the bound did not
    /// kill it (a lowered knob, say). A peak that could not be read is no reason: the counters
    /// alone then carry the kill.
    PeakBelowBound,
}

/// Whose limit raised the out-of-memory kills a leaf counted.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OomCause {
    /// The leaf's own `memory.max` (its local out-of-memory count moved).
    LeafBound,
    /// Not the leaf's own bound: an outer level's limit or the machine's (the leaf counted kills
    /// but no out-of-memory event of its own).
    NotLeafBound,
}

/// Which count an out-of-memory attribution was read from.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OomBasis {
    /// `memory.events.local` `oom`: events raised by the leaf's own limit only.
    Local,
    /// `memory.events` `oom`, because the local file was absent: it also counts events raised in
    /// cgroups below the leaf, which a child may have made, so it is the weaker basis.
    Hierarchical,
}

/// What a leaf's counters saw over one child's life.
///
/// A [`QuotaKill`] in `killed` rests on the counters: SIGKILL not sent by ark, a `memory.max`
/// written and read back, the leaf's own out-of-memory count moved and a kill counted. Where
/// `memory.peak` was read it is evidence too, and a peak short of the bound by more than
/// [`PEAK_TOLERANCE_PAGES`] pages withholds the kill ([`NotPromoted::PeakBelowBound`]); where it
/// could not be read (kernels before 5.19 have none), `memory_peak` is absent and the counters
/// alone carry the kill.
///
/// Under [`Confinement::Cooperative`] these counts show what happened in the leaf. They cannot
/// prove the child stayed within its bound, and cannot be attributed to the child: any process of
/// the same user can write the leaf's knobs or move processes into or out of it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct Breach {
    /// When the child itself was killed for its own bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub killed: Option<QuotaKill>,
    /// Out-of-memory kills of processes in the leaf.
    pub oom_kills: u64,
    /// Forks refused at the process-count ceiling.
    pub pids_max_hits: u64,
    /// Times the leaf was throttled over `memory.high`.
    #[serde(default)]
    pub high_events: u64,
    /// When out-of-memory kills were counted: whose limit raised them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oom_cause: Option<OomCause>,
    /// Which count `oom_cause` was read from; present exactly when `oom_cause` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oom_basis: Option<OomBasis>,
    /// Processes still in the leaf after the child itself exited, killed with the leaf
    /// (`cgroup.kill`) before it was removed.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub remained: u64,
    /// How the child's bound changed after it was set, noticed at settle (kinds only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drift: Vec<Drift>,
    /// The leaf's `memory.peak` at settle, in bytes, where a memory bound was planned and the file
    /// was read; absent when the peak was not available (no such file on this kernel, or
    /// unreadable), which is never a zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_peak: Option<u64>,
    /// Why a kill the leaf's own limit raised is not a quota kill, when it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_promoted: Option<NotPromoted>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl Breach {
    /// A breach that saw nothing yet; fields are filled by what the leaf reported.
    pub fn quiet() -> Self {
        Self {
            killed: None,
            oom_kills: 0,
            pids_max_hits: 0,
            high_events: 0,
            oom_cause: None,
            oom_basis: None,
            remained: 0,
            drift: Vec::new(),
            memory_peak: None,
            not_promoted: None,
        }
    }
}

/// Classify an exit against the leaf's counters before the child started and after it died.
///
/// The exit becomes [`ExitClass::OomKilled`] with a [`QuotaKill`] naming the resource, the limit
/// and the tier only when ALL of these hold:
///
/// - the child died of SIGKILL and ark did not send it (`ark_killed` false);
/// - the leaf carries a memory ceiling that was written and read back (`memory_limit`);
/// - the leaf's OWN limit raised an out-of-memory event: `memory.events.local` `oom` moved. Where
///   that file does not exist, `memory.events` `oom` stands in; it equals the local count for a
///   leaf with no cgroups below it, and a child that made cgroups inside its leaf could move it
///   from below (the weaker fallback);
/// - processes in the leaf were out-of-memory killed (`oom_kill` or `oom_group_kill` moved);
/// - where the leaf's `memory.peak` was read, it came within [`PEAK_TOLERANCE_PAGES`] pages of
///   `page` bytes below the planned limit. A read peak short of that keeps the counts with no
///   `killed` and says why ([`Breach::not_promoted`]). Where no peak could be read (kernels before
///   5.19 have no `memory.peak`), the rules above carry the kill alone and
///   [`Breach::memory_peak`] is absent.
///
/// Without a group kill (`memory.oom.group` off) the counters cannot say which process the killer
/// chose: the kill is recorded as of a process of the leaf ([`KillScope::AProcessOfTheLeaf`]) and
/// the child's class is left as it died.
///
/// `oom_kill` alone is not enough: the kernel counts a kill at the victim's cgroup whichever limit
/// raised it, so an outer or machine limit killing the child moves it too. Such a death keeps its
/// counts in the [`Breach`] with no `killed` and `oom_cause` [`OomCause::NotLeafBound`]. Any other
/// movement (`high`, a refused fork) is kept beside the unchanged class. An unreadable counter
/// moves nothing: a breach is never guessed. Which count the attribution was read from is kept
/// as [`Breach::oom_basis`]. The counts are deltas over the child's whole life, so a leaf-bound
/// kill of a descendant early on, followed later by an outer kill of the child, is still
/// attributed to the leaf.
pub fn classify_exit(
    class: ExitClass,
    before: &LeafEvents,
    after: &LeafEvents,
    memory_limit: Option<u64>,
    tier: &EffectiveTier,
    ark_killed: bool,
    page: u64,
) -> (ExitClass, Option<Breach>) {
    let delta = |a: Option<u64>, b: Option<u64>| match (a, b) {
        (Some(a), Some(b)) => b.saturating_sub(a),
        _ => 0,
    };
    let oom_kills = delta(before.oom_kill, after.oom_kill);
    let group_kills = delta(before.oom_group_kill, after.oom_group_kill);
    let pids_max_hits = delta(before.pids_max, after.pids_max);
    let high_events = delta(before.high, after.high);
    let local = before.local_oom.is_some() && after.local_oom.is_some();
    let own_oom = if local {
        delta(before.local_oom, after.local_oom)
    } else {
        delta(before.oom, after.oom)
    };
    let killed_in_leaf = oom_kills > 0 || group_kills > 0;
    let oom_cause = killed_in_leaf.then_some(if own_oom > 0 {
        OomCause::LeafBound
    } else {
        OomCause::NotLeafBound
    });
    let oom_basis = killed_in_leaf.then_some(if local {
        OomBasis::Local
    } else {
        OomBasis::Hierarchical
    });
    let sigkilled = matches!(class, ExitClass::Signaled { signal: 9, .. });
    let scope = if group_kills > 0 {
        KillScope::Leaf
    } else {
        KillScope::AProcessOfTheLeaf
    };
    let tolerance = page.saturating_mul(PEAK_TOLERANCE_PAGES);
    let (killed, not_promoted) = match memory_limit {
        Some(limit) if sigkilled && !ark_killed && oom_cause == Some(OomCause::LeafBound) => {
            match after.peak {
                Some(peak) if peak.saturating_add(tolerance) < limit => {
                    (None, Some(NotPromoted::PeakBelowBound))
                }
                // Within the tolerance, or no peak to read: the counters carry the kill.
                _ => (
                    Some(QuotaKill {
                        resource: BoundResource::Memory,
                        limit,
                        tier: tier.clone(),
                        scope,
                    }),
                    None,
                ),
            }
        }
        _ => (None, None),
    };
    if killed.is_none() && oom_kills == 0 && pids_max_hits == 0 && high_events == 0 {
        return (class, None);
    }
    let class = if killed
        .as_ref()
        .is_some_and(|kill| kill.scope == KillScope::Leaf)
    {
        ExitClass::OomKilled
    } else {
        class
    };
    (
        class,
        Some(Breach {
            killed,
            oom_kills,
            pids_max_hits,
            high_events,
            oom_cause,
            oom_basis,
            remained: 0,
            drift: Vec::new(),
            memory_peak: memory_limit.and(after.peak),
            not_promoted,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::{
        Boundary, BoundaryKind, CgroupState, Governed, Governing, Hard, Knob, Reading, Unseen,
    };
    use crate::manifest::ResourceQuota;

    const MIB: u64 = 1024 * 1024;

    fn quota() -> ProcessQuota {
        ProcessQuota::default()
    }

    fn envelope(bound: ResourceQuota) -> RuntimeEnvelope {
        RuntimeEnvelope {
            bound,
            ..RuntimeEnvelope::default()
        }
    }

    #[test]
    fn a_child_figure_is_capped_by_the_envelope_and_undeclared_stays_absent() {
        let child = ProcessQuota {
            memory_max_bytes: Some(64 * MIB),
            pids_max: Some(100),
            cpu_share_millis: Some(500),
            ..quota()
        };
        let env = envelope(ResourceQuota {
            memory_bytes: Some(32 * MIB),
            pids: Some(200),
            ..ResourceQuota::default()
        });
        let bound = child_bound(Some(&env), Some(&child));
        assert_eq!(bound.memory_bytes, Some(32 * MIB));
        assert_eq!(bound.pids, Some(100));
        assert_eq!(bound.cpu_share_millis, Some(500));
        assert_eq!(bound.cpu_max_millis, None);
        assert!(bound.oom_group);
        assert_eq!(bound.require, None);

        let nothing = child_bound(None, None);
        assert!(!nothing.declares_anything());
        assert!(nothing.resources().is_empty());
        assert!(plan_writes(&nothing, 4096).unwrap().is_empty());

        let envelope_only = child_bound(
            Some(&envelope(ResourceQuota {
                cpu_millis: Some(1500),
                ..ResourceQuota::default()
            })),
            None,
        );
        assert_eq!(envelope_only.cpu_max_millis, Some(1500));
        assert_eq!(envelope_only.resources(), vec![BoundResource::CpuCeiling]);
    }

    #[test]
    fn the_plan_writes_in_order_and_only_what_was_declared() {
        let bound = ChildBound {
            memory_bytes: Some(32 * MIB + 100),
            cpu_share_millis: Some(2000),
            cpu_max_millis: Some(1500),
            pids: Some(8),
            oom_group: true,
            require: None,
        };
        let plan = plan_writes(&bound, 4096).unwrap();
        let knobs: Vec<_> = plan.iter().map(|write| write.knob).collect();
        assert_eq!(
            knobs,
            vec![
                CgroupKnob::MemoryHigh,
                CgroupKnob::MemoryMax,
                CgroupKnob::MemorySwapMax,
                CgroupKnob::MemoryOomGroup,
                CgroupKnob::PidsMax,
                CgroupKnob::CpuWeight,
                CgroupKnob::CpuMax,
            ]
        );
        let value = |knob| {
            plan.iter()
                .find(|write| write.knob == knob)
                .unwrap()
                .value
                .clone()
        };
        // Rounded down to the page: never looser than declared.
        assert_eq!(value(CgroupKnob::MemoryMax), (32 * MIB).to_string());
        assert_eq!(value(CgroupKnob::MemoryHigh), (31 * MIB).to_string());
        assert_eq!(value(CgroupKnob::MemorySwapMax), "0");
        assert_eq!(value(CgroupKnob::MemoryOomGroup), "1");
        assert_eq!(value(CgroupKnob::PidsMax), "8");
        // Two cores declared: the weight is capped at the default, never above a sibling's.
        assert_eq!(value(CgroupKnob::CpuWeight), "100");
        assert_eq!(value(CgroupKnob::CpuMax), "150000 100000");
        assert_eq!(planned_memory_max(&plan), Some(32 * MIB));

        // Only pids declared: one write. No cpu.max without a hard figure.
        let pids_only = plan_writes(
            &ChildBound {
                pids: Some(4),
                oom_group: true,
                ..ChildBound::default()
            },
            4096,
        )
        .unwrap();
        assert_eq!(pids_only.len(), 1);
        let share_only = plan_writes(
            &ChildBound {
                cpu_share_millis: Some(500),
                ..ChildBound::default()
            },
            4096,
        )
        .unwrap();
        assert_eq!(share_only.len(), 1);
        assert_eq!(share_only[0].knob, CgroupKnob::CpuWeight);
        // An explicit oom_group false is written as 0, not silently overridden.
        let no_group = plan_writes(
            &ChildBound {
                memory_bytes: Some(MIB),
                oom_group: false,
                ..ChildBound::default()
            },
            4096,
        )
        .unwrap();
        assert!(no_group
            .iter()
            .any(|w| w.knob == CgroupKnob::MemoryOomGroup && w.value == "0"));
        // One page exactly: high never exceeds max.
        let page = plan_writes(
            &ChildBound {
                memory_bytes: Some(4096),
                oom_group: true,
                ..ChildBound::default()
            },
            4096,
        )
        .unwrap();
        assert_eq!(page[1].value, "4096");
        assert_eq!(page[0].value, "4096");
        // The smallest hard cpu figure the kernel takes is written as declared.
        let slow = plan_writes(
            &ChildBound {
                cpu_max_millis: Some(CPU_CEILING_MIN_MILLIS),
                ..ChildBound::default()
            },
            4096,
        )
        .unwrap();
        assert_eq!(slow[0].value, "1000 100000");
    }

    #[test]
    fn a_figure_the_kernel_cannot_express_is_refused_never_raised() {
        let tiny = ChildBound {
            memory_bytes: Some(10),
            oom_group: true,
            ..ChildBound::default()
        };
        let why = plan_writes(&tiny, 4096).unwrap_err();
        assert_eq!(
            why,
            Unexpressible {
                resource: BoundResource::Memory,
                declared: 10,
                minimum: 4096,
            }
        );
        assert!(why.to_string().contains("one page"), "{why}");
        let slow = ChildBound {
            cpu_max_millis: Some(CPU_CEILING_MIN_MILLIS - 1),
            ..ChildBound::default()
        };
        assert_eq!(
            plan_writes(&slow, 4096).unwrap_err().resource,
            BoundResource::CpuCeiling
        );
        assert_eq!(CPU_CEILING_MIN_MILLIS, 10);
    }

    #[test]
    fn an_absent_swap_knob_holds_only_on_a_machine_with_no_swap() {
        assert!(swap_knob_satisfied(true, Some(0)));
        assert!(!swap_knob_satisfied(true, Some(1)));
        assert!(!swap_knob_satisfied(true, None), "unknown swap is not none");
        assert!(!swap_knob_satisfied(false, Some(0)));
    }

    #[test]
    fn read_back_compares_the_kernels_text() {
        let write = KnobWrite {
            knob: CgroupKnob::MemoryMax,
            value: "4096".into(),
        };
        assert!(read_back_matches(&write, "4096\n"));
        assert!(!read_back_matches(&write, "max\n"));
        assert!(!read_back_matches(&write, "8192"));
    }

    /// A record from a newer ark, naming a reason this reader does not know, stays readable:
    /// the reason reads as Unknown and every other field as written.
    #[test]
    fn a_reason_from_a_newer_ark_reads_as_unknown_not_as_a_failed_record() {
        let not_applied: NotApplied = serde_json::from_str(r#""a_reason_added_later""#).unwrap();
        assert_eq!(not_applied, NotApplied::Unknown);
        let known: NotApplied = serde_json::from_str(r#""declined_by_operator""#).unwrap();
        assert_eq!(known, NotApplied::DeclinedByOperator);
        let no_leaf: NoLeaf = serde_json::from_str(r#"{"kind":"a_reason_added_later"}"#).unwrap();
        assert_eq!(no_leaf, NoLeaf::Unknown);
        let known: NoLeaf = serde_json::from_str(r#"{"kind":"shared"}"#).unwrap();
        assert_eq!(known, NoLeaf::Shared);
        // A value this ark once wrote and no longer has (the ledger never refuses a leaf now)
        // reads the same way.
        let removed: NoLeaf = serde_json::from_str(r#"{"kind":"ledger_refused"}"#).unwrap();
        assert_eq!(removed, NoLeaf::Unknown);

        let record = r#"{
            "tier": "none",
            "resources": [{
                "resource": "memory",
                "declared": 1048576,
                "applied": {"by": "not_applied", "why": "a_reason_added_later"},
                "leaf_refused": {"kind": "another_reason_added_later"}
            }],
            "leaf": false,
            "no_leaf": {"kind": "a_reason_added_later"}
        }"#;
        let enforcement: Enforcement = serde_json::from_str(record).unwrap();
        assert_eq!(enforcement.no_leaf, Some(NoLeaf::Unknown));
        assert_eq!(enforcement.resources[0].declared, 1_048_576);
        assert_eq!(
            enforcement.resources[0].applied,
            Applied::NotApplied {
                why: NotApplied::Unknown
            }
        );
        assert_eq!(enforcement.resources[0].leaf_refused, Some(NoLeaf::Unknown));
    }

    /// A resource, a knob or a way of holding a resource that this reader does not know (written
    /// by a newer ark) stays readable, and never reads as a better tier than None: an unknown way
    /// is not a leaf, an rlimit or an outer limit.
    #[test]
    fn a_resource_knob_or_way_from_a_newer_ark_reads_as_unknown_never_a_better_tier() {
        let resource: BoundResource = serde_json::from_str(r#""io_bandwidth""#).unwrap();
        assert_eq!(resource, BoundResource::Unknown);
        let knob: CgroupKnob = serde_json::from_str(r#""io_max""#).unwrap();
        assert_eq!(knob, CgroupKnob::Unknown);
        assert_eq!(knob.resource(), BoundResource::Unknown);
        let applied: Applied = serde_json::from_str(r#"{"by": "a_way_added_later"}"#).unwrap();
        assert_eq!(applied, Applied::Unknown);
        assert_eq!(applied.tier(), EffectiveTier::None);
        // Known values read as before.
        let known: Applied = serde_json::from_str(r#"{"by": "leaf"}"#).unwrap();
        assert_eq!(known.tier(), EffectiveTier::Enforced);

        let record = r#"{
            "tier": "none",
            "resources": [{
                "resource": "io_bandwidth",
                "declared": 7,
                "applied": {"by": "a_way_added_later"},
                "leaf_refused": {"kind": "knob_refused", "knob": "io_max"}
            }],
            "leaf": false
        }"#;
        let enforcement: Enforcement = serde_json::from_str(record).unwrap();
        let read = &enforcement.resources[0];
        assert_eq!(read.resource, BoundResource::Unknown);
        assert_eq!(read.declared, 7);
        assert_eq!(read.applied.tier(), EffectiveTier::None);
        assert_eq!(
            read.leaf_refused,
            Some(NoLeaf::KnobRefused {
                knob: CgroupKnob::Unknown
            })
        );
        assert!(
            enforcement.summary().contains("Unknown 7"),
            "{}",
            enforcement.summary()
        );
    }

    /// A declared share can only lower a child's weight: whatever it declares, the `cpu.weight`
    /// written is at most the default a sibling nobody configured (ark, the peer daemon) has.
    #[test]
    fn a_declared_share_never_writes_a_weight_above_the_default() {
        for (share, written) in [
            (0, "1"),
            (10, "1"),
            (250, "25"),
            (999, "99"),
            (1000, "100"),
            (1500, "100"),
            (64_000, "100"),
            (100_000, "100"),
            (u32::MAX, "100"),
        ] {
            let bound = ChildBound {
                cpu_share_millis: Some(share),
                ..ChildBound::default()
            };
            let plan = plan_writes(&bound, 4096).unwrap();
            let weight = plan
                .iter()
                .find(|write| write.knob == CgroupKnob::CpuWeight)
                .map(|write| write.value.as_str());
            assert_eq!(weight, Some(written), "share {share}");
            assert!(
                weight_from_millis(share) <= DEFAULT_CPU_WEIGHT,
                "share {share}"
            );
        }
    }

    #[test]
    fn share_maps_to_weight_and_nice_never_below_zero() {
        assert_eq!(weight_from_millis(1000), 100);
        assert_eq!(weight_from_millis(0), 1);
        assert_eq!(weight_from_millis(u32::MAX), 100);
        assert_eq!(nice_from_millis(1000), 0);
        assert_eq!(
            nice_from_millis(4000),
            0,
            "raising priority is not available"
        );
        assert_eq!(nice_from_millis(500), 3);
        assert_eq!(nice_from_millis(10), 19);
    }

    fn resource(resource: BoundResource, applied: Applied) -> ResourceEnforcement {
        ResourceEnforcement {
            resource,
            declared: 1,
            applied,
            leaf_refused: None,
            notes: Vec::new(),
            cpu_weight: None,
        }
    }

    /// The tier decision table, as built.
    #[test]
    fn the_tier_is_the_lowest_any_declared_resource_reached() {
        use BoundResource::{CpuShare, Memory, Pids};
        let outer = Applied::Outer {
            enforcer: OuterEnforcer::ServiceManager,
        };
        let none = Applied::NotApplied {
            why: NotApplied::ProcessRlimitIsPerUser,
        };
        let cases: Vec<(Vec<ResourceEnforcement>, EffectiveTier)> = vec![
            (vec![], EffectiveTier::None),
            (
                vec![resource(Memory, Applied::Leaf)],
                EffectiveTier::Enforced,
            ),
            (
                vec![
                    resource(Memory, Applied::Leaf),
                    resource(Pids, Applied::Leaf),
                ],
                EffectiveTier::Enforced,
            ),
            (
                vec![
                    resource(Memory, Applied::Leaf),
                    resource(CpuShare, Applied::Nice { value: 3 }),
                ],
                EffectiveTier::Bounded,
            ),
            (
                vec![resource(Memory, Applied::Rlimit)],
                EffectiveTier::Bounded,
            ),
            (
                vec![
                    resource(Memory, Applied::Rlimit),
                    resource(Pids, outer.clone()),
                ],
                EffectiveTier::Delegated,
            ),
            (vec![resource(Pids, outer)], EffectiveTier::Delegated),
            (
                vec![
                    resource(Memory, Applied::Rlimit),
                    resource(Pids, none.clone()),
                ],
                EffectiveTier::None,
            ),
            (vec![resource(Pids, none)], EffectiveTier::None),
        ];
        for (resources, expected) in cases {
            assert_eq!(decide_tier(&resources), expected, "{resources:?}");
        }
    }

    #[test]
    fn a_requirement_is_met_only_at_or_above_its_rung() {
        assert!(meets(&EffectiveTier::Enforced, &EffectiveTier::Enforced));
        assert!(!meets(&EffectiveTier::Bounded, &EffectiveTier::Enforced));
        assert!(!meets(&EffectiveTier::Delegated, &EffectiveTier::Bounded));
        assert!(meets(&EffectiveTier::Bounded, &EffectiveTier::Delegated));
        assert!(meets(&EffectiveTier::None, &EffectiveTier::None));
        assert!(!meets(&EffectiveTier::None, &EffectiveTier::Intrinsic));
    }

    /// Unknown is the lowest rung as achieved (equal to None, not below it), and never met as
    /// required, whatever path built the requirement.
    #[test]
    fn an_unknown_tier_ranks_with_none_as_achieved_and_is_never_met_as_required() {
        let all = [
            EffectiveTier::Enforced,
            EffectiveTier::Bounded,
            EffectiveTier::Delegated,
            EffectiveTier::Intrinsic,
            EffectiveTier::None,
            EffectiveTier::Unknown,
        ];
        for achieved in &all {
            assert!(
                !meets(achieved, &EffectiveTier::Unknown),
                "{achieved:?} met a required Unknown"
            );
        }
        for required in &all[..5] {
            assert_eq!(
                meets(&EffectiveTier::Unknown, required),
                meets(&EffectiveTier::None, required),
                "an achieved Unknown and None differ against {required:?}"
            );
        }
    }

    #[test]
    fn without_a_leaf_only_memory_and_a_share_have_a_per_child_rlimit() {
        let bound = ChildBound {
            memory_bytes: Some(MIB),
            cpu_share_millis: Some(500),
            pids: Some(4),
            ..ChildBound::default()
        };
        assert_eq!(
            fallback(BoundResource::Memory, &bound, None, Some(0)),
            Applied::Rlimit
        );
        assert_eq!(
            fallback(BoundResource::CpuShare, &bound, None, Some(0)),
            Applied::Nice { value: 3 }
        );
        assert_eq!(
            fallback(BoundResource::Pids, &bound, None, Some(0)),
            Applied::NotApplied {
                why: NotApplied::ProcessRlimitIsPerUser
            }
        );
        assert_eq!(
            fallback(
                BoundResource::Pids,
                &bound,
                Some(OuterEnforcer::ClusterAgent),
                Some(0)
            ),
            Applied::Outer {
                enforcer: OuterEnforcer::ClusterAgent
            }
        );
        let hard = ChildBound {
            cpu_max_millis: Some(500),
            cpu_share_millis: Some(500),
            ..ChildBound::default()
        };
        assert_eq!(
            fallback(BoundResource::CpuCeiling, &hard, None, Some(0)),
            Applied::NotApplied {
                why: NotApplied::NoRlimitForCpuCeiling
            }
        );
    }

    #[test]
    fn a_share_is_held_by_an_inherited_nice_only_when_it_was_read_and_holds() {
        let half = ChildBound {
            cpu_share_millis: Some(500),
            ..ChildBound::default()
        };
        let whole = ChildBound {
            cpu_share_millis: Some(1000),
            ..ChildBound::default()
        };
        let share = |bound: &ChildBound, inherited| {
            fallback(BoundResource::CpuShare, bound, None, inherited)
        };
        // A niced ark: the child inherits a lower priority than the share asks; its own record.
        let inherited = share(&half, Some(10));
        assert_eq!(inherited, Applied::Inherited { value: 10 });
        assert_eq!(inherited.tier(), EffectiveTier::Bounded);
        assert_eq!(
            share(&half, Some(3)),
            Applied::Inherited { value: 3 },
            "equal to the target holds it"
        );
        // Unreadable: nothing holds it, and it says why.
        let unread = share(&half, None);
        assert_eq!(
            unread,
            Applied::NotApplied {
                why: NotApplied::NiceUnreadable
            }
        );
        assert_eq!(unread.tier(), EffectiveTier::None);
        // A share at the default weight with ark at the default holds nothing.
        let default = share(&whole, Some(0));
        assert_eq!(
            default,
            Applied::NotApplied {
                why: NotApplied::ShareAtOrAboveDefaultWeight
            }
        );
        assert_eq!(default.tier(), EffectiveTier::None);
        // Above the default weight, or with ark raised above the default, the same.
        let above = ChildBound {
            cpu_share_millis: Some(4000),
            ..ChildBound::default()
        };
        assert_eq!(share(&above, Some(0)), default);
        assert_eq!(share(&whole, Some(-5)), default);
        // A niced ark holds even a default share, below what any process gets.
        assert_eq!(share(&whole, Some(5)), Applied::Inherited { value: 5 });
        // A raised ark with a share below the default weight: the share's nice is applied.
        assert_eq!(share(&half, Some(-5)), Applied::Nice { value: 3 });
        let record = ResourceEnforcement {
            resource: BoundResource::CpuShare,
            declared: 500,
            applied: Applied::Inherited { value: 10 },
            leaf_refused: None,
            notes: Vec::new(),
            cpu_weight: None,
        };
        assert!(Enforcement {
            tier: decide_tier(std::slice::from_ref(&record)),
            resources: vec![record],
            leaf: false,
            no_leaf: None,
            refused_below: None,
            started_then_killed: false,
            withdrawn: None,
            confinement: Confinement::Cooperative,
        }
        .summary()
        .contains("by the inherited nice 10"));
    }

    fn chain(enforcer: Enforcer, writable: Option<bool>, at: Level) -> LimitChain {
        let reading = Reading::Limit(MIB);
        LimitChain {
            hard: Hard {
                memory_bytes: Some(8 * MIB),
                cores: Some(4),
                cores_source: crate::limits::CoresSource::CpuInfo,
                virtual_machine: Some(false),
            },
            boundaries: vec![Boundary {
                kind: BoundaryKind::ServiceManagerScope,
                enforcer,
                source: "/fixture".into(),
                writable,
                memory_max: reading,
                memory_high: Reading::NoLimit,
                cpu_quota_millis: Reading::NoLimit,
                cpuset_cpus: Reading::NoLimit,
                pids_max: Reading::NoLimit,
            }],
            cgroup: CgroupState::Unknown {
                reason: "fixture".into(),
            },
            governing: Governing {
                memory: Some(Governed {
                    value: MIB,
                    at,
                    enforcer,
                    knob: Knob::MemoryMax,
                    incomplete: false,
                    unseen: Unseen::default(),
                }),
                cpu_millis: None,
                pids: None,
            },
        }
    }

    #[test]
    fn an_outer_enforcer_is_named_only_for_an_unwritable_group_level() {
        let outer = chain(Enforcer::ClusterAgent, Some(false), Level::Boundary(0));
        assert_eq!(
            outer_for(&outer, BoundResource::Memory),
            Some(OuterEnforcer::ClusterAgent)
        );
        // Not governed for pids: nothing holds it from outside.
        assert_eq!(outer_for(&outer, BoundResource::Pids), None);
        // A level this process may write is not an outer enforcer's.
        let own = chain(Enforcer::ServiceManager, Some(true), Level::Boundary(0));
        assert_eq!(outer_for(&own, BoundResource::Memory), None);
        // The machine's total is not a group limit.
        let machine = chain(Enforcer::Machine, Some(false), Level::Machine);
        assert_eq!(outer_for(&machine, BoundResource::Memory), None);
        // Unknown writability is not proof the level is ours.
        let unasked = chain(Enforcer::ServiceManager, None, Level::Boundary(0));
        assert_eq!(
            outer_for(&unasked, BoundResource::Memory),
            Some(OuterEnforcer::ServiceManager)
        );
    }

    #[test]
    fn event_files_parse_by_key_and_unreadable_is_unknown() {
        let memory = "low 0\nhigh 12\nmax 30\noom 2\noom_kill 1\noom_group_kill 1\n";
        assert_eq!(event_count(memory, "oom_kill"), Some(1));
        assert_eq!(event_count(memory, "oom_group_kill"), Some(1));
        assert_eq!(event_count(memory, "oom"), Some(2));
        assert_eq!(event_count("max 3\n", "max"), Some(3));
        assert_eq!(event_count("max x\n", "max"), None);
        assert_eq!(event_count("", "max"), None);
    }

    #[test]
    fn an_enforcement_record_without_confinement_reads_as_cooperative() {
        let record: Enforcement = serde_json::from_str(
            r#"{"tier":"bounded","resources":[{"resource":"memory","declared":1048576,
                "applied":{"by":"rlimit"}}],"leaf":false}"#,
        )
        .unwrap();
        assert_eq!(record.confinement, Confinement::Cooperative);
        assert_eq!(record.tier, EffectiveTier::Bounded);
    }

    #[test]
    fn the_basis_of_an_out_of_memory_attribution_is_recorded() {
        let sigkill = ExitClass::Signaled {
            signal: 9,
            core_dumped: false,
        };
        let tier = EffectiveTier::Enforced;
        let events = |kill, oom, local| LeafEvents {
            oom_kill: Some(kill),
            oom_group_kill: Some(0),
            oom: Some(oom),
            high: Some(0),
            local_oom: local,
            pids_max: Some(0),
            peak: Some(32 * MIB),
        };
        let basis = |before: &LeafEvents, after: &LeafEvents| {
            let (_, breach) =
                classify_exit(sigkill, before, after, Some(32 * MIB), &tier, false, 4096);
            let breach = breach.unwrap();
            (breach.oom_cause, breach.oom_basis)
        };
        assert_eq!(
            basis(&events(0, 0, Some(0)), &events(1, 1, Some(1))),
            (Some(OomCause::LeafBound), Some(OomBasis::Local))
        );
        assert_eq!(
            basis(&events(0, 0, None), &events(1, 1, None)),
            (Some(OomCause::LeafBound), Some(OomBasis::Hierarchical))
        );
        assert_eq!(
            basis(&events(0, 0, None), &events(1, 0, None)),
            (Some(OomCause::NotLeafBound), Some(OomBasis::Hierarchical))
        );
        // No kill counted: no cause, so no basis either.
        let (_, breach) = classify_exit(
            sigkill,
            &events(0, 0, Some(0)),
            &LeafEvents {
                high: Some(2),
                ..events(0, 0, Some(0))
            },
            Some(32 * MIB),
            &tier,
            false,
            4096,
        );
        assert_eq!(breach.unwrap().oom_basis, None);
        // A record written before the basis existed still reads, without one.
        let old: Breach =
            serde_json::from_str(r#"{"oom_kills":1,"pids_max_hits":0,"oom_cause":"leaf_bound"}"#)
                .unwrap();
        assert_eq!(old.oom_basis, None);
    }

    #[test]
    fn a_memory_kill_is_promoted_unless_a_read_peak_fell_short_of_the_bound() {
        const PAGE: u64 = 4096;
        let limit = 32 * MIB;
        let sigkill = ExitClass::Signaled {
            signal: 9,
            core_dumped: false,
        };
        let tier = EffectiveTier::Enforced;
        let zero = LeafEvents {
            oom_kill: Some(0),
            oom_group_kill: Some(0),
            oom: Some(0),
            high: Some(0),
            local_oom: Some(0),
            pids_max: Some(0),
            peak: None,
        };
        let killed_at = |peak: Option<u64>| LeafEvents {
            oom_kill: Some(1),
            oom_group_kill: Some(1),
            oom: Some(1),
            high: Some(2),
            local_oom: Some(1),
            pids_max: Some(0),
            peak,
        };
        let classify = |after: &LeafEvents| {
            classify_exit(sigkill, &zero, after, Some(limit), &tier, false, PAGE)
        };

        // At the bound, and within the tolerance of 8 pages below it: the bound's kill.
        for peak in [limit, limit - PAGE, limit - 8 * PAGE] {
            let (class, breach) = classify(&killed_at(Some(peak)));
            assert_eq!(class, ExitClass::OomKilled, "peak {peak}");
            let breach = breach.unwrap();
            assert!(breach.killed.is_some());
            assert_eq!(breach.memory_peak, Some(peak));
            assert_eq!(breach.not_promoted, None);
        }

        // Read, and short of the tolerance: the counts stay, the kill is not the bound's, and why.
        let (class, breach) = classify(&killed_at(Some(limit - 9 * PAGE)));
        assert_eq!(class, sigkill);
        let breach = breach.unwrap();
        assert_eq!(breach.killed, None);
        assert_eq!(breach.oom_kills, 1);
        assert_eq!(breach.high_events, 2);
        assert_eq!(breach.memory_peak, Some(limit - 9 * PAGE));
        assert_eq!(breach.not_promoted, Some(NotPromoted::PeakBelowBound));

        // No memory.peak on this kernel (before 5.19): the counters alone carry the kill, and the
        // breach says the peak was not available.
        let (class, breach) = classify(&killed_at(None));
        assert_eq!(class, ExitClass::OomKilled);
        let breach = breach.unwrap();
        assert!(breach.killed.is_some());
        assert_eq!(breach.memory_peak, None);
        assert_eq!(breach.not_promoted, None);

        // Not the leaf's own limit: nothing to promote, so no reason either.
        let outer = LeafEvents {
            oom: Some(0),
            local_oom: Some(0),
            ..killed_at(Some(limit - 9 * PAGE))
        };
        let (_, breach) = classify(&outer);
        assert_eq!(breach.unwrap().not_promoted, None);
    }

    #[test]
    fn a_peak_is_over_its_bound_only_past_the_tolerance() {
        const PAGE: u64 = 4096;
        let limit = 32 * MIB;
        assert!(!peak_over_bound(limit, limit - PAGE, PAGE));
        assert!(!peak_over_bound(limit, limit, PAGE));
        assert!(!peak_over_bound(limit, limit + 8 * PAGE, PAGE));
        assert!(peak_over_bound(limit, limit + 8 * PAGE + 1, PAGE));
        assert!(!peak_over_bound(u64::MAX, u64::MAX, PAGE));
    }

    #[test]
    fn without_a_group_kill_a_quota_kill_is_of_a_process_of_the_leaf() {
        let limit = 32 * MIB;
        let sigkill = ExitClass::Signaled {
            signal: 9,
            core_dumped: false,
        };
        let zero = LeafEvents {
            oom_kill: Some(0),
            oom_group_kill: Some(0),
            oom: Some(0),
            high: Some(0),
            local_oom: Some(0),
            pids_max: Some(0),
            peak: None,
        };
        // memory.oom.group off: one process was killed; the counters cannot say it was the child.
        let one = LeafEvents {
            oom_kill: Some(1),
            oom_group_kill: Some(0),
            oom: Some(1),
            high: Some(0),
            local_oom: Some(1),
            pids_max: Some(0),
            peak: Some(limit),
        };
        let (class, breach) = classify_exit(
            sigkill,
            &zero,
            &one,
            Some(limit),
            &EffectiveTier::Enforced,
            false,
            4096,
        );
        assert_eq!(
            class, sigkill,
            "the child's death is not attributed to the bound"
        );
        let killed = breach
            .unwrap()
            .killed
            .expect("the bound killed in the leaf");
        assert_eq!(killed.scope, KillScope::AProcessOfTheLeaf);
        let json = serde_json::to_string(&killed).unwrap();
        assert!(json.contains("a_process_of_the_leaf"), "{json}");
        // A record written before the scope existed reads as the leaf's.
        let old: QuotaKill =
            serde_json::from_str(r#"{"resource":"memory","limit":1,"tier":"enforced"}"#).unwrap();
        assert_eq!(old.scope, KillScope::Leaf);
    }

    #[test]
    fn an_exit_coinciding_with_an_oom_kill_is_a_quota_kill_and_nothing_else_is() {
        let zero = LeafEvents {
            oom_kill: Some(0),
            oom_group_kill: Some(0),
            oom: Some(0),
            high: Some(0),
            local_oom: Some(0),
            pids_max: Some(0),
            peak: Some(0),
        };
        // The leaf's own limit: its local out-of-memory count moved, and it killed.
        let own = LeafEvents {
            oom_kill: Some(1),
            oom_group_kill: Some(1),
            oom: Some(1),
            high: Some(4),
            local_oom: Some(1),
            pids_max: Some(0),
            peak: Some(32 * MIB),
        };
        let sigkill = ExitClass::Signaled {
            signal: 9,
            core_dumped: false,
        };
        let tier = EffectiveTier::Enforced;

        let (class, breach) =
            classify_exit(sigkill, &zero, &own, Some(32 * MIB), &tier, false, 4096);
        assert_eq!(class, ExitClass::OomKilled);
        let breach = breach.unwrap();
        assert_eq!(
            breach.killed,
            Some(QuotaKill {
                resource: BoundResource::Memory,
                limit: 32 * MIB,
                tier: EffectiveTier::Enforced,
                scope: KillScope::Leaf,
            })
        );
        assert_eq!(breach.high_events, 4);
        assert_eq!(breach.oom_cause, Some(OomCause::LeafBound));

        // ark sent the SIGKILL itself: the counts stay, the kill is not the bound's.
        let (class, breach) =
            classify_exit(sigkill, &zero, &own, Some(32 * MIB), &tier, true, 4096);
        assert_eq!(class, sigkill);
        assert_eq!(breach.unwrap().killed, None);

        // An outer or machine limit killed the child: the leaf counted the kill but raised no
        // out-of-memory event of its own.
        let outer = LeafEvents {
            local_oom: Some(0),
            oom: Some(0),
            ..own
        };
        let (class, breach) =
            classify_exit(sigkill, &zero, &outer, Some(32 * MIB), &tier, false, 4096);
        assert_eq!(
            class, sigkill,
            "an outer kill is not this leaf's quota kill"
        );
        let breach = breach.unwrap();
        assert_eq!(breach.killed, None);
        assert_eq!(breach.oom_kills, 1);
        assert_eq!(breach.oom_cause, Some(OomCause::NotLeafBound));

        // No memory.events.local: the hierarchical oom count stands in.
        let no_local = LeafEvents {
            local_oom: None,
            ..zero
        };
        let own_no_local = LeafEvents {
            local_oom: None,
            ..own
        };
        let (class, _) = classify_exit(
            sigkill,
            &no_local,
            &own_no_local,
            Some(MIB),
            &tier,
            false,
            4096,
        );
        assert_eq!(class, ExitClass::OomKilled);

        // A SIGKILL with no counter movement is an ordinary signal death.
        assert_eq!(
            classify_exit(sigkill, &zero, &zero, Some(32 * MIB), &tier, false, 4096),
            (sigkill, None)
        );
        // A clean exit after a grandchild's OOM kill is not the child's quota kill.
        let (class, breach) = classify_exit(
            ExitClass::Exited { code: 0 },
            &zero,
            &own,
            Some(MIB),
            &tier,
            false,
            4096,
        );
        assert_eq!(class, ExitClass::Exited { code: 0 });
        let breach = breach.unwrap();
        assert_eq!(breach.killed, None);
        assert_eq!(breach.oom_kills, 1);
        // Unreadable counters never promote.
        let unknown = LeafEvents::default();
        assert_eq!(
            classify_exit(sigkill, &unknown, &own, Some(MIB), &tier, false, 4096),
            (sigkill, None)
        );
        // Pids hits are kept beside an unchanged class.
        let forked = LeafEvents {
            pids_max: Some(3),
            ..zero
        };
        let (class, breach) = classify_exit(
            ExitClass::Exited { code: 2 },
            &zero,
            &forked,
            None,
            &tier,
            false,
            4096,
        );
        assert_eq!(class, ExitClass::Exited { code: 2 });
        assert_eq!(breach.unwrap().pids_max_hits, 3);
        // No memory ceiling written: an OOM kill is not this child's quota kill.
        let (class, _) = classify_exit(sigkill, &zero, &own, None, &tier, false, 4096);
        assert_eq!(class, sigkill);
    }

    #[test]
    fn a_quota_without_the_new_fields_keeps_its_historical_bytes() {
        let historical = ProcessQuota {
            memory_max_bytes: Some(1),
            ..quota()
        };
        assert_eq!(
            serde_json::to_string(&historical).unwrap(),
            r#"{"memory_max_bytes":1}"#
        );
        let required = ProcessQuota {
            require_tier: Some(EffectiveTier::Enforced),
            ..quota()
        };
        assert_eq!(
            serde_json::to_string(&required).unwrap(),
            r#"{"require_tier":"enforced"}"#
        );
    }

    #[test]
    fn records_name_kind_enforcer_and_tier_and_never_a_path() {
        let enforcement = Enforcement {
            tier: EffectiveTier::Delegated,
            resources: vec![ResourceEnforcement {
                resource: BoundResource::Pids,
                declared: 8,
                applied: Applied::Outer {
                    enforcer: OuterEnforcer::ServiceManager,
                },
                leaf_refused: None,
                notes: Vec::new(),
                cpu_weight: None,
            }],
            leaf: false,
            no_leaf: Some(NoLeaf::Shared),
            refused_below: None,
            started_then_killed: false,
            withdrawn: None,
            confinement: Confinement::Cooperative,
        };
        let json = serde_json::to_string(&enforcement).unwrap();
        assert!(!json.contains('/'), "{json}");
        // Kinds only: no host process counts.
        assert!(json.contains(r#""no_leaf":{"kind":"shared"}"#), "{json}");
        assert!(json.contains("service_manager"), "{json}");
        let summary = enforcement.summary();
        assert!(!summary.contains('/'), "{summary}");
        assert!(summary.starts_with("tier delegated"), "{summary}");
        let share = Enforcement {
            tier: EffectiveTier::Enforced,
            resources: vec![ResourceEnforcement {
                resource: BoundResource::CpuShare,
                declared: 500,
                applied: Applied::Leaf,
                leaf_refused: None,
                notes: Vec::new(),
                cpu_weight: None,
            }],
            leaf: true,
            no_leaf: None,
            refused_below: None,
            started_then_killed: false,
            withdrawn: None,
            confinement: Confinement::Cooperative,
        };
        assert!(
            share
                .summary()
                .contains("CpuShare 500 (a share, not a ceiling)"),
            "{}",
            share.summary()
        );
        let back: Enforcement = serde_json::from_str(&json).unwrap();
        assert_eq!(back, enforcement);
        assert!(
            share.summary().contains("in its own leaf (cooperative)"),
            "{}",
            share.summary()
        );
    }

    #[test]
    fn a_guest_is_admitted_only_at_enforced_and_isolated() {
        let at = |tier, confinement| Enforcement {
            tier,
            confinement,
            resources: Vec::new(),
            leaf: true,
            no_leaf: None,
            refused_below: None,
            started_then_killed: false,
            withdrawn: None,
        };
        assert!(!at(EffectiveTier::Enforced, Confinement::Cooperative).admits_guest());
        assert!(!at(EffectiveTier::Bounded, Confinement::Isolated).admits_guest());
        assert!(at(EffectiveTier::Enforced, Confinement::Isolated).admits_guest());
        assert_eq!(Confinement::default(), Confinement::Cooperative);
        let json =
            serde_json::to_string(&at(EffectiveTier::Enforced, Confinement::Cooperative)).unwrap();
        assert!(json.contains(r#""confinement":"cooperative""#), "{json}");
        let drift = serde_json::to_string(&vec![
            Drift::KnobChanged {
                knob: CgroupKnob::MemoryMax,
            },
            Drift::LeftLeaf,
        ])
        .unwrap();
        assert_eq!(
            drift,
            r#"[{"kind":"knob_changed","knob":"memory_max"},{"kind":"left_leaf"}]"#
        );
    }

    /// S: a tier or confinement this build does not know is read, as the lowest, rather than
    /// making the passport that carries it unreadable; it prints as unknown.
    #[test]
    fn an_unknown_tier_or_confinement_reads_as_the_lowest() {
        let tier: EffectiveTier = serde_json::from_str(r#""sealed_by_a_newer_ark""#).unwrap();
        assert_eq!(tier, EffectiveTier::Unknown);
        assert_eq!(tier_rank(&tier), tier_rank(&EffectiveTier::None));
        assert!(!meets(&tier, &EffectiveTier::Intrinsic));
        let confinement: Confinement = serde_json::from_str(r#""sealed""#).unwrap();
        assert_eq!(confinement, Confinement::Unknown);
        let enforcement = Enforcement {
            tier: EffectiveTier::Enforced,
            confinement,
            ..unbounded(&ChildBound::default(), NotApplied::Unknown)
        };
        assert!(!enforcement.admits_guest());
        let unknown = Enforcement {
            tier,
            ..enforcement
        };
        assert!(unknown.summary().starts_with("tier unknown"));
        // AD 3: a refusal names the required tier in the same lowercase.
        let refused = Enforcement {
            refused_below: Some(EffectiveTier::Intrinsic),
            ..unknown.clone()
        };
        assert!(
            refused.summary().ends_with("; refused: requires intrinsic"),
            "{}",
            refused.summary()
        );
        // The known spellings are unchanged.
        let known: EffectiveTier = serde_json::from_str(r#""enforced""#).unwrap();
        assert_eq!(known, EffectiveTier::Enforced);
    }
}
