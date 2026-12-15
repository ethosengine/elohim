//! The limit chain: what limit this device answers to, sensed once.
//!
//! Three readers used to sense memory from three places and disagreed inside a container. This
//! module is the one fold they now share. A reader (`elohim-device-runtime::limits`) collects
//! the raw text of the kernel's files; everything here is pure: it parses that text, names each
//! enclosing level, and picks the limit that governs.
//!
//! The chain has three parts:
//!
//! - [`Hard`]: what the kernel reports for the machine (memory total, cores). When the machine
//!   is itself virtual the true machine limit is invisible, and [`Hard::virtual_machine`] says so.
//! - [`Boundary`]: each enclosing virtual limit, leaf to root, with its kind, the place it was
//!   read from, who enforces it, and whether this process may write it.
//! - [`Governing`]: per resource, the tightest KNOWN limit in the chain and its enforcer. An
//!   unknown stays unknown: a level whose file is missing, unreadable or malformed contributes
//!   no number, and the governed answer is marked [`Governed::incomplete`] instead, with the
//!   reasons the fold knows in [`Governed::unseen`].
//!
//! Not sensed: a scheduler affinity mask (`sched_setaffinity`, `taskset`) narrows the processors
//! a process may run on without any cgroup file saying so. Only `cpuset.cpus.effective` is read.
//!
//! # Device-private and ephemeral
//!
//! The chain is rebuilt by sensing and never written to disk as inventory. It may be shown on
//! device-local surfaces, and it never crosses to a peer: a cgroup path carries a uid and session
//! names. Like rail R-P4's `DeviceFacts` in `placement-core`, no type here is `Serialize`; a
//! device-local display form for `--json` status is a distinct type owned by its surface.
//!
//! ```compile_fail,E0277
//! use ark_core::limits::LimitChain;
//! fn leaks(chain: &LimitChain) -> String { serde_json::to_string(chain).unwrap() }
//! ```

use std::{collections::BTreeSet, path::PathBuf};

use crate::manifest::ResourceQuota;

/// The resources the chain governs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Resource {
    /// Memory, in bytes.
    Memory,
    /// Processor time, in thousandths of a core.
    Cpu,
    /// Process and thread count.
    Pids,
}

/// What one level says about one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading<T> {
    /// This level imposes no limit (`max`, or the controller is not enabled here).
    NoLimit,
    /// This level imposes this limit.
    Limit(T),
    /// The level could not be read, or what it said could not be parsed.
    Unknown,
}

impl<T: Copy> Reading<T> {
    /// The limit, when this level states one.
    pub fn limit(&self) -> Option<T> {
        match self {
            Self::Limit(value) => Some(*value),
            Self::NoLimit | Self::Unknown => None,
        }
    }

    fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown)
    }
}

/// The raw outcome of reading one file, before any parsing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileText {
    /// The file does not exist.
    Missing,
    /// The file exists and could not be read.
    Unreadable,
    /// The file's contents.
    Text(String),
}

/// What enclosing level a boundary is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundaryKind {
    /// The machine itself is a virtual machine; its host's limit is invisible from inside.
    VirtualMachine,
    /// A workload level a cluster agent manages (its QoS slices and per-workload levels).
    ClusterWorkload,
    /// A container's own level.
    Container,
    /// A service manager slice (`*.slice`).
    ServiceManagerSlice,
    /// A service manager scope (`*.scope`).
    ServiceManagerScope,
    /// A service manager service (`*.service`).
    ServiceManagerService,
    /// A cgroup level nothing above names.
    PlainCgroup,
}

/// Who enforces a limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enforcer {
    /// The machine as the kernel reports it.
    Machine,
    /// A cluster agent (it writes the workload and container levels it manages).
    ClusterAgent,
    /// The service manager (systemd or its peers).
    ServiceManager,
    /// A container runtime outside any cluster.
    ContainerRuntime,
    /// The device's own envelope. Reserved: the envelope writes no level of its own yet.
    Envelope,
    /// Nothing sensed names who enforces it.
    Unknown,
}

/// The kernel file a governed number came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    /// `MemTotal` in `/proc/meminfo`.
    MemTotal,
    /// The processor count the kernel reports.
    Cores,
    /// `memory.max`.
    MemoryMax,
    /// `memory.high`: the throttle point; reclaim pressure starts here.
    MemoryHigh,
    /// `cpu.max` (quota over period).
    CpuMax,
    /// `cpuset.cpus.effective` (the processors this level may run on).
    CpusetCpus,
    /// `pids.max`.
    PidsMax,
}

/// Where the processor count in [`Hard`] came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoresSource {
    /// The `processor` lines of `/proc/cpuinfo`: the machine's count.
    CpuInfo,
    /// The scheduler's available parallelism, used only when `/proc/cpuinfo` is unreadable.
    /// It is already narrowed by affinity and cgroup quota, so it may understate the machine.
    Parallelism,
    /// Neither could be read.
    Unknown,
}

/// What the kernel reports for the machine. Every value here is reported, not measured: when
/// the machine is virtual, these are the guest's numbers and the host's limit is invisible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hard {
    /// `MemTotal`, in bytes.
    pub memory_bytes: Option<u64>,
    /// Processor count.
    pub cores: Option<u32>,
    /// Where [`Self::cores`] came from.
    pub cores_source: CoresSource,
    /// Whether the machine is itself virtual (the `hypervisor` cpu flag or a known DMI vendor);
    /// `None` when neither could be read.
    pub virtual_machine: Option<bool>,
}

/// One enclosing virtual limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Boundary {
    /// What this level is.
    pub kind: BoundaryKind,
    /// Who enforces it.
    pub enforcer: Enforcer,
    /// The cgroup directory (or file) this level was read from.
    pub source: PathBuf,
    /// Whether this process may write this level: create a child under it and write its
    /// `cgroup.subtree_control`. `None` when that could not be asked.
    pub writable: Option<bool>,
    /// `memory.max`.
    pub memory_max: Reading<u64>,
    /// `memory.high`.
    pub memory_high: Reading<u64>,
    /// `cpu.max`, as thousandths of a core.
    pub cpu_quota_millis: Reading<u32>,
    /// `cpuset.cpus.effective`, as a processor count.
    pub cpuset_cpus: Reading<u32>,
    /// `pids.max`.
    pub pids_max: Reading<u32>,
}

impl Boundary {
    fn readings(&self, resource: Resource) -> [(Knob, Reading<u64>); 2] {
        let wide = |reading: Reading<u32>, scale: u64| match reading {
            Reading::Limit(value) => Reading::Limit(u64::from(value).saturating_mul(scale)),
            Reading::NoLimit => Reading::NoLimit,
            Reading::Unknown => Reading::Unknown,
        };
        match resource {
            Resource::Memory => [
                (Knob::MemoryMax, self.memory_max),
                (Knob::MemoryHigh, self.memory_high),
            ],
            Resource::Cpu => [
                (Knob::CpuMax, wide(self.cpu_quota_millis, 1)),
                (Knob::CpusetCpus, wide(self.cpuset_cpus, 1000)),
            ],
            Resource::Pids => [
                (Knob::PidsMax, wide(self.pids_max, 1)),
                (Knob::PidsMax, Reading::NoLimit),
            ],
        }
    }
}

/// Where in the chain a governed limit sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// The machine ([`Hard`]).
    Machine,
    /// The boundary at this index of [`LimitChain::boundaries`] (0 is the leaf).
    Boundary(usize),
}

/// The limit one resource answers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Governed<T> {
    /// The limit.
    pub value: T,
    /// Where it sits.
    pub at: Level,
    /// Who enforces it.
    pub enforcer: Enforcer,
    /// Which kernel file stated it.
    pub knob: Knob,
    /// True when a tighter limit may exist unseen ([`Unseen::any`] of `unseen`). The value is
    /// still the tightest known; it is not a guess.
    pub incomplete: bool,
    /// Why a tighter limit may exist unseen.
    pub unseen: Unseen,
}

/// Why a governed limit may not be the tightest: each reason the fold knows. All false means
/// every level that could limit this resource was seen and read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unseen {
    /// The kernel did not report the machine's own number (memory total or cores).
    pub machine: bool,
    /// A cgroup level's file was missing where it should exist, unreadable or malformed.
    pub unreadable_level: bool,
    /// The machine is virtual: the host's limit on it is invisible from inside.
    pub virtual_machine: bool,
    /// The top visible level is a namespace root: the levels above it exist and are hidden.
    pub hidden_ancestors: bool,
    /// The resource's controller is attached to a cgroup-v1 hierarchy, which is not parsed.
    pub v1_controller: bool,
    /// Cgroup membership was v1-only or could not be read: no level was seen at all.
    pub cgroup_unseen: bool,
}

impl Unseen {
    /// Whether any reason holds.
    pub fn any(&self) -> bool {
        self.machine
            || self.unreadable_level
            || self.virtual_machine
            || self.hidden_ancestors
            || self.v1_controller
            || self.cgroup_unseen
    }
}

/// Per resource, the tightest known limit in the chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Governing {
    /// Memory, in bytes.
    pub memory: Option<Governed<u64>>,
    /// Processor time, in thousandths of a core.
    pub cpu_millis: Option<Governed<u32>>,
    /// Kernel tasks (processes and their threads, as `pids.max` counts them), as the request
    /// counts them.
    pub pids: Option<Governed<u32>>,
}

impl Governing {
    /// The governing processor count, as whole cores: the quota rounded down, at least one. A
    /// sub-core quota (say a `cpu.max` of half a core) therefore rounds UP to one core here,
    /// more than the quota allows; a reader that admits by cores should read
    /// [`Governing::cpu_millis`] when the difference matters.
    pub fn cores(&self) -> Option<u32> {
        self.cpu_millis.map(|cpu| (cpu.value / 1000).max(1))
    }

    /// The governing limits as the envelope's own quota shape. Disk is not sensed here.
    pub fn quota(&self) -> ResourceQuota {
        ResourceQuota {
            memory_bytes: self.memory.map(|memory| memory.value),
            cpu_millis: self.cpu_millis.map(|cpu| cpu.value),
            pids: self.pids.map(|pids| pids.value),
            disk_bytes: None,
        }
    }
}

/// How this process's cgroup membership was seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CgroupState {
    /// A cgroup-v2 path was read. `v1_held` names resources whose controller is attached to a
    /// cgroup-v1 hierarchy instead, which this module does not parse: those stay unknown.
    Unified {
        /// The process's cgroup-v2 path, as `/proc/self/cgroup` names it.
        leaf: String,
        /// Resources governed by a v1 hierarchy.
        v1_held: BTreeSet<Resource>,
        /// The top visible level is a namespace root: its ancestors exist and are not visible.
        ancestors_hidden: bool,
    },
    /// Only cgroup-v1 lines: boundaries are unknown, and this module does not parse v1.
    V1Only,
    /// Membership could not be read or resolved.
    Unknown {
        /// Why.
        reason: String,
    },
}

/// The sensed answer to "what limit do I answer to". Not `Serialize`: see the module doc.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitChain {
    /// What the kernel reports for the machine.
    pub hard: Hard,
    /// Enclosing virtual limits, leaf first.
    pub boundaries: Vec<Boundary>,
    /// How cgroup membership was seen.
    pub cgroup: CgroupState,
    /// Per resource, the limit that governs.
    pub governing: Governing,
}

impl LimitChain {
    /// Whether this process may write its own cgroup level (the leaf), which is what delegating
    /// a subtree to the envelope requires. False when there is no visible leaf.
    pub fn leaf_writable(&self) -> bool {
        self.boundaries.first().is_some_and(|leaf| {
            leaf.kind != BoundaryKind::VirtualMachine && leaf.writable == Some(true)
        })
    }
}

/// The machine files a reader collected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineObservation {
    /// `/proc/meminfo`.
    pub meminfo: FileText,
    /// `/proc/cpuinfo`.
    pub cpuinfo: FileText,
    /// The scheduler's available parallelism, when it could be asked.
    pub parallelism: Option<u32>,
    /// DMI `sys_vendor`.
    pub dmi_vendor: FileText,
    /// DMI `product_name`.
    pub dmi_product: FileText,
}

/// One cgroup-v2 level's files, as a reader collected them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelObservation {
    /// The level's cgroup path (`/` for the visible root).
    pub cgroup_path: String,
    /// The directory it was read from.
    pub dir: PathBuf,
    /// `cgroup.controllers`.
    pub controllers: FileText,
    /// `memory.max`.
    pub memory_max: FileText,
    /// `memory.high`.
    pub memory_high: FileText,
    /// `cpu.max`.
    pub cpu_max: FileText,
    /// `cpuset.cpus.effective`.
    pub cpuset_cpus_effective: FileText,
    /// `pids.max`.
    pub pids_max: FileText,
    /// Whether this process may write the level.
    pub writable: Option<bool>,
}

/// Signs that the visible cgroup root is a container's namespace root.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Markers {
    /// A cluster agent placed this process (its service-account mount or environment).
    pub cluster: bool,
    /// A container runtime placed this process (`/.dockerenv`, `/run/.containerenv`, `container=`).
    pub container: bool,
}

/// What the cgroup2 mount's root says about the levels above the visible root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountRoot {
    /// The mount's root is `/`: the tree is mounted whole from its root. Inside a private cgroup
    /// namespace the kernel also says `/` (the root is namespace-relative), so this alone does not
    /// prove nothing is hidden; the marker rule still applies.
    Whole,
    /// The mount's root is a path below `/`: a namespaced or bind-mounted subtree, so the levels
    /// above it exist and are hidden, whatever the leaf and the markers say.
    Subtree,
    /// `/proc/self/mountinfo` was unreadable, or names no cgroup2 mount at the mount point read.
    /// Unknown is not "nothing hidden": the marker rule decides, as it did without this reading.
    Unknown,
}

/// Find the cgroup2 entry of `/proc/self/mountinfo` mounted at `mount_point` and say what its root
/// is. Fields: id, parent, major:minor, root, mount point, options, optional fields, `-`, fstype.
///
/// When mounts are stacked at the same point, the kernel lists them in mount order and the last
/// one is the one visible there, so the last matching entry answers.
pub fn parse_mount_root(mountinfo: &FileText, mount_point: &str) -> MountRoot {
    let FileText::Text(text) = mountinfo else {
        return MountRoot::Unknown;
    };
    let mut visible = MountRoot::Unknown;
    for line in text.lines() {
        let Some((head, tail)) = line.split_once(" - ") else {
            continue;
        };
        if tail.split_whitespace().next() != Some("cgroup2") {
            continue;
        }
        let mut fields = head.split_whitespace();
        let (Some(root), Some(point)) = (fields.nth(3), fields.next()) else {
            continue;
        };
        if point != mount_point {
            continue;
        }
        visible = if root == "/" {
            MountRoot::Whole
        } else {
            MountRoot::Subtree
        };
    }
    visible
}

/// What a reader saw of the cgroup hierarchy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CgroupObservation {
    /// A unified (v2) membership and its levels, leaf first, up to the visible root.
    Unified {
        /// The membership as parsed.
        membership: Membership,
        /// The levels read, leaf first.
        levels: Vec<LevelObservation>,
        /// What the cgroup2 mount's root says about the levels above the visible root.
        mount: MountRoot,
    },
    /// Only v1 membership lines.
    V1Only,
    /// Membership could not be read or resolved.
    Unknown {
        /// Why.
        reason: String,
    },
}

/// `/proc/self/cgroup`, parsed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Membership {
    /// The `0::` line's path, when present.
    pub unified: Option<String>,
    /// Controllers attached to v1 hierarchies (`memory`, `cpu`, …); named hierarchies excluded.
    pub v1_controllers: BTreeSet<String>,
}

/// Parse `/proc/self/cgroup`. Handles the hybrid layout: a `0::` line beside v1 lines.
pub fn parse_membership(text: &str) -> Membership {
    let mut membership = Membership::default();
    for line in text.lines() {
        let mut parts = line.splitn(3, ':');
        let (Some(id), Some(controllers), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if id == "0" && controllers.is_empty() {
            membership.unified = Some(path.to_owned());
        } else {
            membership.v1_controllers.extend(
                controllers
                    .split(',')
                    .filter(|name| !name.is_empty() && !name.starts_with("name="))
                    .map(str::to_owned),
            );
        }
    }
    membership
}

/// Parse a byte limit (`memory.max`, `memory.high`): `max` is no limit.
pub fn parse_bytes(text: &str) -> Reading<u64> {
    match text.trim() {
        "max" => Reading::NoLimit,
        value => value.parse().map_or(Reading::Unknown, Reading::Limit),
    }
}

/// Parse `pids.max`: `max` is no limit.
pub fn parse_pids(text: &str) -> Reading<u32> {
    match text.trim() {
        "max" => Reading::NoLimit,
        value => value.parse().map_or(Reading::Unknown, Reading::Limit),
    }
}

/// Parse `cpu.max` (`<quota> <period>` in microseconds, or `max <period>`) to thousandths of a
/// core.
pub fn parse_cpu_max(text: &str) -> Reading<u32> {
    let mut fields = text.split_whitespace();
    let (Some(quota), Some(period), None) = (fields.next(), fields.next(), fields.next()) else {
        return Reading::Unknown;
    };
    let Ok(period) = period.parse::<u64>() else {
        return Reading::Unknown;
    };
    if period == 0 {
        return Reading::Unknown;
    }
    if quota == "max" {
        return Reading::NoLimit;
    }
    quota.parse::<u64>().map_or(Reading::Unknown, |quota| {
        let millis = quota.saturating_mul(1000) / period;
        Reading::Limit(u32::try_from(millis).unwrap_or(u32::MAX))
    })
}

/// Count the processors in a cpu list (`0-3,8,10-11`). A span too wide to count is unknown.
/// Overlapping ranges are not de-duplicated: the kernel does not emit them.
pub fn parse_cpu_list(text: &str) -> Reading<u32> {
    let text = text.trim();
    if text.is_empty() {
        return Reading::Unknown;
    }
    let mut count: u32 = 0;
    for part in text.split(',') {
        let span = match part.split_once('-') {
            None => part.parse::<u32>().ok().map(|_| 1),
            Some((low, high)) => match (low.parse::<u32>(), high.parse::<u32>()) {
                (Ok(low), Ok(high)) if low <= high => (high - low).checked_add(1),
                _ => None,
            },
        };
        let Some(span) = span else {
            return Reading::Unknown;
        };
        count = count.saturating_add(span);
    }
    Reading::Limit(count)
}

/// Name a cgroup level by its path: its kind and who enforces it.
///
/// `path` is the level's cgroup path. The visible root (`/`) is only a boundary when it carries
/// limit files, which means it is a namespace root; `markers` then name what placed it.
pub fn classify(path: &str, markers: Markers) -> (BoundaryKind, Enforcer) {
    let components: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let Some(name) = components.last().copied() else {
        return if markers.cluster {
            (BoundaryKind::Container, Enforcer::ClusterAgent)
        } else if markers.container {
            (BoundaryKind::Container, Enforcer::ContainerRuntime)
        } else {
            (BoundaryKind::PlainCgroup, Enforcer::Unknown)
        };
    };
    let in_cluster = components.iter().any(|part| part.starts_with("kubepods"));
    let runtime_named = [
        "cri-containerd-",
        "crio-",
        "docker-",
        "libpod-",
        "containerd-",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix));
    let bare_id = name.len() == 64 && name.bytes().all(|byte| byte.is_ascii_hexdigit());
    if runtime_named || (in_cluster && bare_id) {
        let enforcer = if in_cluster {
            Enforcer::ClusterAgent
        } else {
            Enforcer::ContainerRuntime
        };
        return (BoundaryKind::Container, enforcer);
    }
    if in_cluster {
        return (BoundaryKind::ClusterWorkload, Enforcer::ClusterAgent);
    }
    if name.ends_with(".scope") {
        (BoundaryKind::ServiceManagerScope, Enforcer::ServiceManager)
    } else if name.ends_with(".slice") {
        (BoundaryKind::ServiceManagerSlice, Enforcer::ServiceManager)
    } else if name.ends_with(".service") {
        (
            BoundaryKind::ServiceManagerService,
            Enforcer::ServiceManager,
        )
    } else {
        (BoundaryKind::PlainCgroup, Enforcer::Unknown)
    }
}

const VM_VENDORS: &[&str] = &[
    "qemu",
    "kvm",
    "vmware",
    "virtualbox",
    "innotek",
    "xen",
    "bochs",
    "parallels",
    "amazon ec2",
    "google compute engine",
    "openstack",
    "virtual machine",
];

fn sense_hard(machine: &MachineObservation) -> Hard {
    let memory_bytes = match &machine.meminfo {
        FileText::Text(text) => text.lines().find_map(|line| {
            let kib = line.strip_prefix("MemTotal:")?.split_whitespace().next()?;
            kib.parse::<u64>().ok()?.checked_mul(1024)
        }),
        FileText::Missing | FileText::Unreadable => None,
    };
    let cpuinfo = match &machine.cpuinfo {
        FileText::Text(text) => Some(text.as_str()),
        FileText::Missing | FileText::Unreadable => None,
    };
    let counted = cpuinfo
        .map(|text| {
            text.lines()
                .filter(|line| {
                    line.split_once(':')
                        .is_some_and(|(key, _)| key.trim() == "processor")
                })
                .count()
        })
        .filter(|count| *count > 0)
        .and_then(|count| u32::try_from(count).ok());
    let (cores, cores_source) = match (counted, machine.parallelism) {
        (Some(count), _) => (Some(count), CoresSource::CpuInfo),
        (None, Some(parallelism)) => (Some(parallelism), CoresSource::Parallelism),
        (None, None) => (None, CoresSource::Unknown),
    };
    let flags = cpuinfo.and_then(|text| {
        text.lines().find(|line| {
            line.split_once(':')
                .is_some_and(|(key, _)| key.trim() == "flags")
        })
    });
    let flagged = flags.map(|line| line.split_whitespace().any(|flag| flag == "hypervisor"));
    let dmi: Vec<String> = [&machine.dmi_vendor, &machine.dmi_product]
        .into_iter()
        .filter_map(|file| match file {
            FileText::Text(text) => Some(text.trim().to_lowercase()),
            FileText::Missing | FileText::Unreadable => None,
        })
        .collect();
    let dmi_virtual = (!dmi.is_empty()).then(|| {
        dmi.iter()
            .any(|value| VM_VENDORS.iter().any(|vendor| value.contains(vendor)))
    });
    let virtual_machine = match (flagged, dmi_virtual) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), _) | (_, Some(false)) => Some(false),
        (None, None) => None,
    };
    Hard {
        memory_bytes,
        cores,
        cores_source,
        virtual_machine,
    }
}

fn controller_set(file: &FileText) -> Option<BTreeSet<&str>> {
    match file {
        FileText::Text(text) => Some(text.split_whitespace().collect()),
        FileText::Missing | FileText::Unreadable => None,
    }
}

fn read_level<T>(
    file: &FileText,
    controller: &str,
    controllers: Option<&BTreeSet<&str>>,
    parse: fn(&str) -> Reading<T>,
) -> Reading<T> {
    match file {
        FileText::Text(text) => parse(text),
        FileText::Unreadable => Reading::Unknown,
        // A missing file is "no limit here" only when the level says the controller is not
        // enabled for it; otherwise the file should exist and its absence is unknown.
        FileText::Missing => match controllers {
            Some(set) if !set.contains(controller) => Reading::NoLimit,
            _ => Reading::Unknown,
        },
    }
}

fn is_hierarchy_root(level: &LevelObservation) -> bool {
    level.cgroup_path.trim_end_matches('/').is_empty()
        && [&level.memory_max, &level.cpu_max, &level.pids_max]
            .iter()
            .all(|file| **file == FileText::Missing)
}

fn boundary_of(level: &LevelObservation, markers: Markers) -> Boundary {
    let (kind, enforcer) = classify(&level.cgroup_path, markers);
    let controllers = controller_set(&level.controllers);
    let controllers = controllers.as_ref();
    Boundary {
        kind,
        enforcer,
        source: level.dir.clone(),
        writable: level.writable,
        memory_max: read_level(&level.memory_max, "memory", controllers, parse_bytes),
        memory_high: read_level(&level.memory_high, "memory", controllers, parse_bytes),
        cpu_quota_millis: read_level(&level.cpu_max, "cpu", controllers, parse_cpu_max),
        cpuset_cpus: read_level(
            &level.cpuset_cpus_effective,
            "cpuset",
            controllers,
            parse_cpu_list,
        ),
        pids_max: read_level(&level.pids_max, "pids", controllers, parse_pids),
    }
}

fn v1_resource(controller: &str) -> Option<Resource> {
    match controller {
        "memory" => Some(Resource::Memory),
        "cpu" | "cpuacct" | "cpuset" => Some(Resource::Cpu),
        "pids" => Some(Resource::Pids),
        _ => None,
    }
}

fn govern(
    resource: Resource,
    hard: Option<(u64, Knob)>,
    boundaries: &[Boundary],
    base: Unseen,
) -> Option<Governed<u64>> {
    // The machine is considered first, and a boundary replaces the current answer only when it
    // is strictly tighter: a boundary that restates the machine does not govern, and among equal
    // boundaries the leaf-most (the first to be charged) governs.
    let mut best = hard.map(|(value, knob)| Governed {
        value,
        at: Level::Machine,
        enforcer: Enforcer::Machine,
        knob,
        incomplete: false,
        unseen: Unseen::default(),
    });
    let mut unseen = base;
    for (index, boundary) in boundaries.iter().enumerate() {
        for (knob, reading) in boundary.readings(resource) {
            if reading.is_unknown() {
                if boundary.kind == BoundaryKind::VirtualMachine {
                    unseen.virtual_machine = true;
                } else {
                    unseen.unreadable_level = true;
                }
            }
            if let Some(value) = reading.limit() {
                if best.is_none_or(|current| value < current.value) {
                    best = Some(Governed {
                        value,
                        at: Level::Boundary(index),
                        enforcer: boundary.enforcer,
                        knob,
                        incomplete: false,
                        unseen: Unseen::default(),
                    });
                }
            }
        }
    }
    best.map(|governed| Governed {
        incomplete: unseen.any(),
        unseen,
        ..governed
    })
}

fn narrow(governed: Option<Governed<u64>>) -> Option<Governed<u32>> {
    governed.map(|governed| Governed {
        value: u32::try_from(governed.value).unwrap_or(u32::MAX),
        at: governed.at,
        enforcer: governed.enforcer,
        knob: governed.knob,
        incomplete: governed.incomplete,
        unseen: governed.unseen,
    })
}

/// Fold what a reader collected into the chain. Pure: the same observations give the same chain.
pub fn fold(
    machine: &MachineObservation,
    cgroup: &CgroupObservation,
    markers: Markers,
) -> LimitChain {
    let hard = sense_hard(machine);
    let (mut boundaries, state) = match cgroup {
        CgroupObservation::Unified {
            membership,
            levels,
            mount,
        } => {
            let visible: Vec<&LevelObservation> = levels
                .iter()
                .filter(|level| !is_hierarchy_root(level))
                .collect();
            // A visible `/` is a namespace root, not the host's root, when it carries limit files,
            // or when a container or cluster agent placed this process AT that root (its own leaf
            // is `/`): a namespace root may carry no limit files of its own, its limits sitting
            // on the hidden levels above. A placed process whose leaf sits deeper sees the host's
            // own tree, whose `/` hides nothing. A mount whose root is a subtree hides the levels
            // above it whatever the leaf and the markers say; an unreadable mountinfo leaves the
            // marker rule to decide.
            let at_root = membership
                .unified
                .as_deref()
                .is_some_and(|leaf| leaf.trim_end_matches('/').is_empty());
            let placed = (markers.cluster || markers.container) && at_root;
            let ancestors_hidden = *mount == MountRoot::Subtree
                || levels.last().is_some_and(|top| {
                    top.cgroup_path.trim_end_matches('/').is_empty()
                        && (placed || !is_hierarchy_root(top))
                });
            let boundaries = visible
                .iter()
                .map(|level| boundary_of(level, markers))
                .collect();
            let v1_held = membership
                .v1_controllers
                .iter()
                .filter_map(|name| v1_resource(name))
                .collect();
            (
                boundaries,
                CgroupState::Unified {
                    leaf: membership.unified.clone().unwrap_or_default(),
                    v1_held,
                    ancestors_hidden,
                },
            )
        }
        CgroupObservation::V1Only => (Vec::new(), CgroupState::V1Only),
        CgroupObservation::Unknown { reason } => (
            Vec::new(),
            CgroupState::Unknown {
                reason: reason.clone(),
            },
        ),
    };
    if hard.virtual_machine == Some(true) {
        boundaries.push(Boundary {
            kind: BoundaryKind::VirtualMachine,
            enforcer: Enforcer::Unknown,
            source: PathBuf::from(if matches!(machine.cpuinfo, FileText::Text(_)) {
                "/proc/cpuinfo"
            } else {
                "/sys/class/dmi/id"
            }),
            writable: Some(false),
            memory_max: Reading::Unknown,
            memory_high: Reading::Unknown,
            cpu_quota_millis: Reading::Unknown,
            cpuset_cpus: Reading::Unknown,
            pids_max: Reading::Unknown,
        });
    }
    // What is unseen before any boundary is read. Memory and cpu have a machine number, and an
    // unknown one may be tighter than every boundary; pids has none to miss.
    let base = |resource: Resource, machine_unknown: bool| {
        let mut unseen = Unseen {
            machine: machine_unknown,
            ..Unseen::default()
        };
        match &state {
            CgroupState::Unified {
                v1_held,
                ancestors_hidden,
                ..
            } => {
                unseen.hidden_ancestors = *ancestors_hidden;
                unseen.v1_controller = v1_held.contains(&resource);
            }
            CgroupState::V1Only | CgroupState::Unknown { .. } => unseen.cgroup_unseen = true,
        }
        unseen
    };
    let memory = govern(
        Resource::Memory,
        hard.memory_bytes.map(|bytes| (bytes, Knob::MemTotal)),
        &boundaries,
        base(Resource::Memory, hard.memory_bytes.is_none()),
    );
    let cpu = govern(
        Resource::Cpu,
        hard.cores
            .map(|cores| (u64::from(cores).saturating_mul(1000), Knob::Cores)),
        &boundaries,
        base(Resource::Cpu, hard.cores.is_none()),
    );
    let pids = govern(
        Resource::Pids,
        None,
        &boundaries,
        base(Resource::Pids, false),
    );
    LimitChain {
        hard,
        boundaries,
        cgroup: state,
        governing: Governing {
            memory,
            cpu_millis: narrow(cpu),
            pids: narrow(pids),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn text(value: &str) -> FileText {
        FileText::Text(value.to_owned())
    }

    fn machine(mem_kib: u64, cores: usize, flags: &str) -> MachineObservation {
        let cpuinfo: String = (0..cores)
            .map(|index| format!("processor\t: {index}\nflags\t\t: {flags}\n\n"))
            .collect();
        MachineObservation {
            meminfo: text(&format!("MemTotal:       {mem_kib} kB\nMemFree: 1 kB\n")),
            cpuinfo: text(&cpuinfo),
            parallelism: Some(1),
            dmi_vendor: FileText::Missing,
            dmi_product: FileText::Missing,
        }
    }

    fn level(path: &str, controllers: &str) -> LevelObservation {
        LevelObservation {
            cgroup_path: path.to_owned(),
            dir: PathBuf::from(format!("/sys/fs/cgroup{path}")),
            controllers: text(controllers),
            memory_max: FileText::Missing,
            memory_high: FileText::Missing,
            cpu_max: FileText::Missing,
            cpuset_cpus_effective: FileText::Missing,
            pids_max: FileText::Missing,
            writable: Some(false),
        }
    }

    fn unlimited(path: &str) -> LevelObservation {
        LevelObservation {
            memory_max: text("max\n"),
            memory_high: text("max\n"),
            cpu_max: text("max 100000\n"),
            pids_max: text("max\n"),
            ..level(path, "cpu memory pids")
        }
    }

    fn unified(leaf: &str, levels: Vec<LevelObservation>) -> CgroupObservation {
        mounted(leaf, levels, MountRoot::Unknown)
    }

    fn mounted(leaf: &str, levels: Vec<LevelObservation>, mount: MountRoot) -> CgroupObservation {
        CgroupObservation::Unified {
            membership: parse_membership(&format!("1:net_cls:/\n0::{leaf}\n")),
            levels,
            mount,
        }
    }

    #[test]
    fn parsers_read_max_numbers_and_refuse_garbage() {
        assert_eq!(parse_bytes("max\n"), Reading::NoLimit);
        assert_eq!(parse_bytes("1024\n"), Reading::Limit(1024));
        assert_eq!(parse_bytes("lots"), Reading::Unknown);
        assert_eq!(parse_cpu_max("max 100000"), Reading::NoLimit);
        assert_eq!(parse_cpu_max("150000 100000\n"), Reading::Limit(1500));
        assert_eq!(parse_cpu_max("150000 0"), Reading::Unknown);
        assert_eq!(parse_cpu_max("150000"), Reading::Unknown);
        assert_eq!(parse_cpu_list("0-3,8,10-11\n"), Reading::Limit(7));
        assert_eq!(parse_cpu_list(""), Reading::Unknown);
        assert_eq!(parse_cpu_list("3-1"), Reading::Unknown);
        assert_eq!(parse_pids("37439\n"), Reading::Limit(37439));
    }

    #[test]
    fn membership_reads_the_unified_line_beside_v1_lines() {
        let membership = parse_membership(
            "1:net_cls:/\n0::/user.slice/user-1000.slice/user@1000.service/app.slice/x.scope\n",
        );
        assert_eq!(
            membership.unified.as_deref(),
            Some("/user.slice/user-1000.slice/user@1000.service/app.slice/x.scope")
        );
        assert!(membership.v1_controllers.contains("net_cls"));
        let named = parse_membership("1:name=systemd:/x\n4:cpu,cpuacct:/y\n");
        assert_eq!(named.unified, None);
        assert_eq!(
            named.v1_controllers.into_iter().collect::<Vec<_>>(),
            ["cpu", "cpuacct"]
        );
    }

    #[test]
    fn bare_metal_under_a_user_scope_is_governed_by_the_machine() {
        let leaf = "/user.slice/user-1000.slice/user@1000.service/app.slice/vte.scope";
        let chain = fold(
            &machine(32 * 1024 * 1024, 8, "fpu vme sse"),
            &unified(
                leaf,
                vec![
                    LevelObservation {
                        pids_max: text("37439\n"),
                        memory_max: text("max\n"),
                        memory_high: text("max\n"),
                        writable: Some(true),
                        ..level(leaf, "memory pids")
                    },
                    LevelObservation {
                        writable: Some(true),
                        ..unlimited("/user.slice/user-1000.slice/user@1000.service/app.slice")
                    },
                    LevelObservation {
                        writable: Some(true),
                        ..unlimited("/user.slice/user-1000.slice/user@1000.service")
                    },
                    LevelObservation {
                        pids_max: text("82367\n"),
                        ..unlimited("/user.slice/user-1000.slice")
                    },
                    LevelObservation {
                        cpuset_cpus_effective: text("0-7\n"),
                        ..unlimited("/user.slice")
                    },
                    LevelObservation {
                        cpuset_cpus_effective: text("0-7\n"),
                        ..level("/", "cpuset cpu io memory pids")
                    },
                ],
            ),
            Markers::default(),
        );
        assert_eq!(chain.hard.virtual_machine, Some(false));
        assert_eq!(
            chain.boundaries.len(),
            5,
            "the hierarchy root is not a boundary"
        );
        assert_eq!(chain.boundaries[0].kind, BoundaryKind::ServiceManagerScope);
        assert_eq!(
            chain.boundaries[2].kind,
            BoundaryKind::ServiceManagerService
        );
        assert_eq!(chain.boundaries[3].kind, BoundaryKind::ServiceManagerSlice);
        assert!(chain.leaf_writable());
        let memory = chain.governing.memory.unwrap();
        assert_eq!((memory.value, memory.at), (32 * GIB, Level::Machine));
        assert_eq!(memory.enforcer, Enforcer::Machine);
        assert!(!memory.incomplete);
        let cpu = chain.governing.cpu_millis.unwrap();
        assert_eq!(
            (cpu.value, cpu.at),
            (8000, Level::Machine),
            "cpuset 0-7 only restates the machine"
        );
        let pids = chain.governing.pids.unwrap();
        assert_eq!((pids.value, pids.at), (37439, Level::Boundary(0)));
        assert_eq!(pids.enforcer, Enforcer::ServiceManager);
    }

    #[test]
    fn a_cluster_workload_leaf_governs_memory_under_a_larger_host() {
        let workload = "/kubepods.slice/kubepods-burstable.slice/kubepods-burstable-podab12.slice";
        let leaf = format!("{workload}/cri-containerd-0f3e.scope");
        let chain = fold(
            &machine(128 * 1024 * 1024, 32, "fpu"),
            &unified(
                &leaf,
                vec![
                    LevelObservation {
                        memory_max: text(&format!("{}\n", 30 * GIB)),
                        cpu_max: text("800000 100000\n"),
                        ..unlimited(&leaf)
                    },
                    LevelObservation {
                        memory_max: text(&format!("{}\n", 30 * GIB)),
                        ..unlimited(workload)
                    },
                    unlimited("/kubepods.slice/kubepods-burstable.slice"),
                    LevelObservation {
                        memory_max: text(&format!("{}\n", 120 * GIB)),
                        ..unlimited("/kubepods.slice")
                    },
                    level("/", "cpuset cpu memory pids"),
                ],
            ),
            Markers::default(),
        );
        assert_eq!(chain.boundaries[0].kind, BoundaryKind::Container);
        assert_eq!(chain.boundaries[0].enforcer, Enforcer::ClusterAgent);
        assert_eq!(chain.boundaries[1].kind, BoundaryKind::ClusterWorkload);
        let memory = chain.governing.memory.unwrap();
        assert_eq!(memory.value, 30 * GIB);
        assert_eq!(
            memory.at,
            Level::Boundary(0),
            "equal limits: the leaf-most governs"
        );
        assert_eq!(memory.enforcer, Enforcer::ClusterAgent);
        assert_eq!(chain.hard.memory_bytes, Some(128 * GIB));
        assert_eq!(chain.governing.cores(), Some(8));
        assert_eq!(chain.governing.quota().memory_bytes, Some(30 * GIB));
    }

    #[test]
    fn a_namespaced_root_with_limits_is_a_container_boundary_with_hidden_ancestors() {
        let chain = fold(
            &machine(64 * 1024 * 1024, 16, "fpu"),
            &unified(
                "/",
                vec![LevelObservation {
                    memory_max: text(&format!("{}\n", 30 * GIB)),
                    ..unlimited("/")
                }],
            ),
            Markers {
                cluster: true,
                container: false,
            },
        );
        assert_eq!(chain.boundaries.len(), 1);
        assert_eq!(chain.boundaries[0].kind, BoundaryKind::Container);
        let memory = chain.governing.memory.unwrap();
        assert_eq!(
            (memory.value, memory.enforcer),
            (30 * GIB, Enforcer::ClusterAgent)
        );
        assert!(
            memory.incomplete,
            "ancestors above a namespace root are not visible"
        );
    }

    #[test]
    fn a_parent_tighter_than_the_leaf_governs() {
        let chain = fold(
            &machine(32 * 1024 * 1024, 8, "fpu"),
            &unified(
                "/work.slice/build.scope",
                vec![
                    LevelObservation {
                        memory_max: text(&format!("{}\n", 16 * GIB)),
                        ..unlimited("/work.slice/build.scope")
                    },
                    LevelObservation {
                        memory_high: text(&format!("{}\n", 4 * GIB)),
                        memory_max: text(&format!("{}\n", 8 * GIB)),
                        ..unlimited("/work.slice")
                    },
                    level("/", "cpu memory pids"),
                ],
            ),
            Markers::default(),
        );
        let memory = chain.governing.memory.unwrap();
        assert_eq!(memory.value, 4 * GIB);
        assert_eq!(
            (memory.at, memory.knob),
            (Level::Boundary(1), Knob::MemoryHigh)
        );
    }

    #[test]
    fn max_at_every_level_leaves_the_machine_governing() {
        let chain = fold(
            &machine(8 * 1024 * 1024, 4, "fpu"),
            &unified(
                "/a.slice/b.scope",
                vec![
                    unlimited("/a.slice/b.scope"),
                    unlimited("/a.slice"),
                    level("/", "cpu memory pids"),
                ],
            ),
            Markers::default(),
        );
        assert_eq!(chain.governing.memory.unwrap().at, Level::Machine);
        assert_eq!(chain.governing.cpu_millis.unwrap().at, Level::Machine);
        assert_eq!(
            chain.governing.pids, None,
            "no level and no machine number: unknown"
        );
    }

    #[test]
    fn a_virtual_machine_is_marked_and_its_host_limit_is_invisible() {
        let chain = fold(
            &machine(16 * 1024 * 1024, 4, "fpu hypervisor sse"),
            &unified(
                "/a.scope",
                vec![unlimited("/a.scope"), level("/", "memory")],
            ),
            Markers::default(),
        );
        assert_eq!(chain.hard.virtual_machine, Some(true));
        let outer = chain.boundaries.last().unwrap();
        assert_eq!(outer.kind, BoundaryKind::VirtualMachine);
        assert_eq!(outer.memory_max, Reading::Unknown);
        let memory = chain.governing.memory.unwrap();
        assert_eq!((memory.value, memory.at), (16 * GIB, Level::Machine));
        assert!(memory.incomplete);
        assert!(memory.unseen.virtual_machine && !memory.unseen.unreadable_level);

        let dmi = MachineObservation {
            cpuinfo: FileText::Missing,
            dmi_vendor: text("QEMU\n"),
            ..machine(1024, 1, "")
        };
        let chain = fold(&dmi, &CgroupObservation::V1Only, Markers::default());
        assert_eq!(chain.hard.virtual_machine, Some(true));
        assert_eq!(chain.hard.cores_source, CoresSource::Parallelism);
    }

    #[test]
    fn cgroup_v1_only_leaves_boundaries_unknown() {
        let chain = fold(
            &machine(8 * 1024 * 1024, 4, "fpu"),
            &CgroupObservation::V1Only,
            Markers::default(),
        );
        assert!(chain.boundaries.is_empty());
        assert_eq!(chain.cgroup, CgroupState::V1Only);
        let memory = chain.governing.memory.unwrap();
        assert_eq!(memory.at, Level::Machine);
        assert!(memory.incomplete);
        assert!(!chain.leaf_writable());
    }

    #[test]
    fn a_v1_held_controller_stays_unknown_in_the_unified_view() {
        let chain = fold(
            &machine(8 * 1024 * 1024, 4, "fpu"),
            &CgroupObservation::Unified {
                membership: parse_membership("4:memory:/x\n0::/x\n"),
                levels: vec![unlimited("/x"), level("/", "cpu pids")],
                mount: MountRoot::Unknown,
            },
            Markers::default(),
        );
        assert!(chain.governing.memory.unwrap().unseen.v1_controller);
        assert!(!chain.governing.cpu_millis.unwrap().incomplete);
    }

    #[test]
    fn a_narrow_cpuset_governs_cpu() {
        let chain = fold(
            &machine(8 * 1024 * 1024, 8, "fpu"),
            &unified(
                "/pin.slice",
                vec![
                    LevelObservation {
                        cpuset_cpus_effective: text("2-3\n"),
                        ..level("/pin.slice", "cpuset cpu memory pids")
                    },
                    level("/", "cpuset cpu memory pids"),
                ],
            ),
            Markers::default(),
        );
        let cpu = chain.governing.cpu_millis.unwrap();
        assert_eq!((cpu.value, cpu.knob), (2000, Knob::CpusetCpus));
        assert_eq!(chain.governing.cores(), Some(2));
    }

    #[test]
    fn malformed_or_unreadable_files_are_unknown_never_zero() {
        let chain = fold(
            &MachineObservation {
                meminfo: FileText::Unreadable,
                cpuinfo: text("garbage"),
                parallelism: None,
                dmi_vendor: FileText::Unreadable,
                dmi_product: FileText::Missing,
            },
            &unified(
                "/a.scope",
                vec![
                    LevelObservation {
                        memory_max: text("not-a-number"),
                        memory_high: FileText::Unreadable,
                        cpu_max: text("max"),
                        // The level says memory is controlled here, and pids.max is missing.
                        controllers: text("memory pids"),
                        ..level("/a.scope", "")
                    },
                    level("/", "memory pids"),
                ],
            ),
            Markers::default(),
        );
        assert_eq!(chain.hard.memory_bytes, None);
        assert_eq!(chain.hard.cores, None);
        assert_eq!(chain.hard.virtual_machine, None);
        let leaf = &chain.boundaries[0];
        assert_eq!(leaf.memory_max, Reading::Unknown);
        assert_eq!(leaf.memory_high, Reading::Unknown);
        assert_eq!(leaf.cpu_quota_millis, Reading::Unknown);
        assert_eq!(leaf.pids_max, Reading::Unknown);
        assert_eq!(
            leaf.cpuset_cpus,
            Reading::NoLimit,
            "cpuset is not controlled here"
        );
        assert_eq!(chain.governing.memory, None);
        assert_eq!(chain.governing.cpu_millis, None);
    }

    #[test]
    fn hard_unknown_boundary_known_is_incomplete() {
        // The machine number is unreadable; a leaf states a limit. The leaf is the tightest
        // KNOWN limit, but the machine may be tighter still (a 16 GiB machine under a 30 GiB
        // leaf), so the answer must say a limit may exist unseen.
        let chain = fold(
            &MachineObservation {
                meminfo: FileText::Unreadable,
                cpuinfo: text("garbage"),
                parallelism: None,
                ..machine(16 * 1024 * 1024, 4, "fpu")
            },
            &unified(
                "/work.scope",
                vec![
                    LevelObservation {
                        memory_max: text(&format!("{}\n", 30 * GIB)),
                        cpu_max: text("200000 100000\n"),
                        ..unlimited("/work.scope")
                    },
                    level("/", "cpu memory pids"),
                ],
            ),
            Markers::default(),
        );
        assert_eq!(chain.hard.memory_bytes, None);
        assert_eq!(chain.hard.cores, None);
        let memory = chain.governing.memory.unwrap();
        assert_eq!((memory.value, memory.at), (30 * GIB, Level::Boundary(0)));
        assert!(memory.incomplete, "an unknown machine total may be tighter");
        assert_eq!(
            memory.unseen,
            Unseen {
                machine: true,
                ..Unseen::default()
            }
        );
        let cpu = chain.governing.cpu_millis.unwrap();
        assert_eq!((cpu.value, cpu.at), (2000, Level::Boundary(0)));
        assert!(
            cpu.incomplete,
            "an unknown machine core count may be tighter"
        );
        assert!(cpu.unseen.machine);
        let pids = chain.governing.pids;
        assert_eq!(pids, None, "pids has no machine number to miss");
    }

    #[test]
    fn a_cpu_list_whose_span_overflows_is_unknown_never_zero() {
        assert_eq!(parse_cpu_list("0-4294967295"), Reading::Unknown);
        assert_eq!(parse_cpu_list("0-4294967294"), Reading::Limit(u32::MAX));
        assert_eq!(parse_cpu_list("4294967295"), Reading::Limit(1));
    }

    #[test]
    fn a_namespace_root_without_limit_files_under_container_markers_hides_its_ancestors() {
        // A container's cgroup namespace root can carry no limit files of its own (its limits
        // sit on the host-side levels above it). It must not be taken for the host's root.
        for markers in [
            Markers {
                cluster: false,
                container: true,
            },
            Markers {
                cluster: true,
                container: false,
            },
        ] {
            let chain = fold(
                &machine(64 * 1024 * 1024, 16, "fpu"),
                &unified("/", vec![level("/", "cpu memory pids")]),
                markers,
            );
            assert!(chain.boundaries.is_empty());
            assert_eq!(
                chain.cgroup,
                CgroupState::Unified {
                    leaf: "/".into(),
                    v1_held: [].into(),
                    ancestors_hidden: true,
                }
            );
            assert!(chain.governing.memory.unwrap().incomplete);
        }
        // Without markers the same view is the host's own root.
        let host = fold(
            &machine(64 * 1024 * 1024, 16, "fpu"),
            &unified("/", vec![level("/", "cpu memory pids")]),
            Markers::default(),
        );
        assert!(!host.governing.memory.unwrap().incomplete);
    }

    #[test]
    fn a_container_that_sees_the_host_tree_hides_no_ancestors() {
        // A container given the host's cgroup tree: its leaf is a scope below the real root, and
        // the top visible level is that root, with no limit files. Nothing above it is hidden, so
        // the container marker alone must not mark the answer incomplete.
        let leaf = "/system.slice/docker-abc.scope";
        let chain = fold(
            &machine(64 * 1024 * 1024, 16, "fpu"),
            &unified(
                leaf,
                vec![
                    LevelObservation {
                        memory_max: text("1048576\n"),
                        ..unlimited(leaf)
                    },
                    unlimited("/system.slice"),
                    level("/", "cpu memory pids"),
                ],
            ),
            Markers {
                cluster: false,
                container: true,
            },
        );
        assert_eq!(
            chain.cgroup,
            CgroupState::Unified {
                leaf: leaf.into(),
                v1_held: [].into(),
                ancestors_hidden: false,
            }
        );
        let memory = chain.governing.memory.unwrap();
        assert_eq!(memory.value, 1_048_576);
        assert!(!memory.incomplete, "{:?}", memory.unseen);
        assert!(!chain.governing.cpu_millis.unwrap().incomplete);
    }

    #[test]
    fn a_cpuset_on_a_hidden_level_that_restates_the_machine_does_not_govern() {
        // The container's namespace root states only a cpuset equal to the machine. The
        // machine governs cpu, and the answer stays incomplete because the levels above the
        // namespace root are hidden.
        let chain = fold(
            &machine(64 * 1024 * 1024, 8, "fpu"),
            &unified(
                "/",
                vec![LevelObservation {
                    cpuset_cpus_effective: text("0-7\n"),
                    ..level("/", "cpuset cpu memory pids")
                }],
            ),
            Markers {
                cluster: false,
                container: true,
            },
        );
        let cpu = chain.governing.cpu_millis.unwrap();
        assert_eq!((cpu.value, cpu.at), (8000, Level::Machine));
        assert!(cpu.incomplete);
        assert_eq!(
            cpu.unseen,
            Unseen {
                hidden_ancestors: true,
                ..Unseen::default()
            }
        );
    }

    const MOUNTINFO_WHOLE: &str = "22 1 0:21 / /proc rw,nosuid - proc proc rw\n\
        35 24 0:30 / /sys/fs/cgroup rw,nosuid,nodev,noexec,relatime shared:9 - cgroup2 cgroup2 rw\n";
    const MOUNTINFO_SUBTREE: &str =
        "1500 1490 0:30 /system.slice/docker-ab12.scope /sys/fs/cgroup \
        ro,nosuid,nodev,noexec,relatime - cgroup2 cgroup rw\n";

    #[test]
    fn the_cgroup2_mount_root_is_read_at_the_mount_point_the_reader_used() {
        assert_eq!(
            parse_mount_root(&text(MOUNTINFO_WHOLE), "/sys/fs/cgroup"),
            MountRoot::Whole
        );
        assert_eq!(
            parse_mount_root(&text(MOUNTINFO_SUBTREE), "/sys/fs/cgroup"),
            MountRoot::Subtree
        );
        // No cgroup2 entry at that mount point, or no readable file: unknown, never whole.
        assert_eq!(
            parse_mount_root(&text(MOUNTINFO_WHOLE), "/sys/fs/cgroup/unified"),
            MountRoot::Unknown
        );
        assert_eq!(
            parse_mount_root(&FileText::Unreadable, "/sys/fs/cgroup"),
            MountRoot::Unknown
        );
        assert_eq!(
            parse_mount_root(&FileText::Missing, "/sys/fs/cgroup"),
            MountRoot::Unknown
        );
        assert_eq!(
            parse_mount_root(&text("garbage\n"), "/sys/fs/cgroup"),
            MountRoot::Unknown
        );
    }

    #[test]
    fn stacked_cgroup2_mounts_at_one_point_read_the_last_the_visible_one() {
        // A whole-tree mount, then a subtree mounted over it at the same point: the later entry
        // is the one a path under the mount point reaches.
        let stacked = "30 22 0:26 / /sys/fs/cgroup rw,nosuid - cgroup2 cgroup2 rw\n\
                       1500 30 0:26 /system.slice/docker-ab12.scope /sys/fs/cgroup \
                       rw,nosuid - cgroup2 cgroup rw\n";
        assert_eq!(
            parse_mount_root(&text(stacked), "/sys/fs/cgroup"),
            MountRoot::Subtree
        );
        // The other order: the visible mount is whole.
        let restacked = "1500 30 0:26 /system.slice/docker-ab12.scope /sys/fs/cgroup \
                         rw,nosuid - cgroup2 cgroup rw\n\
                         1600 1500 0:26 / /sys/fs/cgroup rw,nosuid - cgroup2 cgroup2 rw\n";
        assert_eq!(
            parse_mount_root(&text(restacked), "/sys/fs/cgroup"),
            MountRoot::Whole
        );
    }

    #[test]
    fn a_subtree_mount_hides_ancestors_whatever_the_leaf_and_the_markers_say() {
        // A namespaced subtree whose visible root carries no limit files, with the process below
        // it: the levels above the mounted subtree are hidden.
        let levels = || vec![unlimited("/init.scope"), level("/", "cpu memory pids")];
        for markers in [
            Markers::default(),
            Markers {
                cluster: false,
                container: true,
            },
        ] {
            let chain = fold(
                &machine(64 * 1024 * 1024, 16, "fpu"),
                &mounted("/init.scope", levels(), MountRoot::Subtree),
                markers,
            );
            let memory = chain.governing.memory.unwrap();
            assert!(memory.incomplete, "{markers:?}");
            assert!(memory.unseen.hidden_ancestors, "{markers:?}");
        }
        // The host's own tree, mounted whole: nothing above its root is hidden.
        let whole = fold(
            &machine(64 * 1024 * 1024, 16, "fpu"),
            &mounted("/init.scope", levels(), MountRoot::Whole),
            Markers::default(),
        );
        assert!(!whole.governing.memory.unwrap().incomplete);
        // Mountinfo unreadable: the marker rule stands as before (here: a deeper leaf).
        let unknown = fold(
            &machine(64 * 1024 * 1024, 16, "fpu"),
            &mounted("/init.scope", levels(), MountRoot::Unknown),
            Markers {
                cluster: false,
                container: true,
            },
        );
        assert!(!unknown.governing.memory.unwrap().incomplete);
        let at_root = fold(
            &machine(64 * 1024 * 1024, 16, "fpu"),
            &mounted("/", vec![level("/", "cpu memory pids")], MountRoot::Unknown),
            Markers {
                cluster: false,
                container: true,
            },
        );
        assert!(at_root.governing.memory.unwrap().incomplete);
    }

    /// The chain has no path off the device: nothing here derives `Serialize`, and the passport
    /// (the record that does cross) names nothing from this module. The needle is split so this
    /// test does not find itself.
    #[test]
    fn the_chain_has_no_path_off_the_device() {
        let derive = format!("{}{}", "Serial", "ize");
        assert!(!include_str!("limits.rs").contains(&format!("derive({derive}")));
        assert!(!include_str!("limits.rs").contains(&format!(", {derive}")));
        let passport = include_str!("passport.rs");
        for needle in ["limits::", "LimitChain", "Governing", "Boundary"] {
            assert!(!passport.contains(needle), "passport.rs names `{needle}`");
        }
    }
}
