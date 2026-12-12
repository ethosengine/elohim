//! The device-local display form of the limit chain, for `epr device status` (human and `--json`).
//!
//! `ark_core::limits::LimitChain` is deliberately not `Serialize`: the chain is device-private
//! (cgroup paths carry a uid and session names) and must never cross to a peer. Status output is
//! a device-local surface, so it gets this separate display type, built only here and only from a
//! chain sensed in this process. It is `Serialize` for `--json` and never `Deserialize`: nothing
//! reads it back, persists it as inventory, or hands it to a posture, roster or derivation note.
//!
//! Two forms. The default ([`LimitsView::summary`]) names where each governing limit sits by kind
//! and enforcer only, with the cgroup state and the boundary count: status output is routinely
//! pasted into notes and commits that leave the device, so it carries no cgroup path. The full
//! chain with each level's source path ([`LimitsView::detailed`]) is device-local diagnostic
//! detail, shown only under `epr device status --limits`.

use ark_core::limits::{
    Boundary, BoundaryKind, CgroupState, CoresSource, Enforcer, Governed, Knob, Level, LimitChain,
    Reading, Resource, Unseen,
};
use serde::Serialize;

/// One level's statement about one value: a number, `max` (no limit here) or `unknown`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ReadingView {
    /// The limit this level states.
    Limit(u64),
    /// `max` or `unknown`.
    Word(&'static str),
}

impl<T: Into<u64> + Copy> From<Reading<T>> for ReadingView {
    fn from(reading: Reading<T>) -> Self {
        match reading {
            Reading::Limit(value) => Self::Limit(value.into()),
            Reading::NoLimit => Self::Word("max"),
            Reading::Unknown => Self::Word("unknown"),
        }
    }
}

impl std::fmt::Display for ReadingView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Limit(value) => write!(f, "{value}"),
            Self::Word(word) => f.write_str(word),
        }
    }
}

/// What the kernel reports for the machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HardView {
    pub memory_bytes: Option<u64>,
    pub cores: Option<u32>,
    pub cores_source: &'static str,
    /// `true`, `false`, or `null` when neither the cpu flags nor DMI could be read.
    pub virtual_machine: Option<bool>,
}

/// One enclosing virtual limit, with the path it was read from. Only in the detailed form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryView {
    pub kind: &'static str,
    pub enforcer: &'static str,
    pub source: String,
    pub writable: Option<bool>,
    pub memory_max: ReadingView,
    pub memory_high: ReadingView,
    pub cpu_quota_millis: ReadingView,
    pub cpuset_cpus: ReadingView,
    pub pids_max: ReadingView,
}

/// The limit one resource answers to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GovernedView {
    pub value: u64,
    /// `machine`, or `boundary:<index>` into the chain (0 is the leaf).
    pub at: String,
    /// The kind of level it sits at: `machine`, or the boundary's kind.
    pub level: &'static str,
    pub enforcer: &'static str,
    pub knob: &'static str,
    /// A tighter limit may exist unseen; `unseen` names why.
    pub incomplete: bool,
    /// The reasons the fold knows, when `incomplete`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unseen: Vec<&'static str>,
}

/// Per resource, the limit the device answers to; `null` stays unknown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoverningView {
    pub memory: Option<GovernedView>,
    pub cpu_millis: Option<GovernedView>,
    pub pids: Option<GovernedView>,
}

/// The chain, as shown on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitsView {
    pub hard: HardView,
    /// `unified`, `v1-only` (boundaries unknown; v1 is not parsed) or `unknown`.
    pub cgroup: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cgroup_note: Option<String>,
    /// How many enclosing limits the chain holds.
    pub boundary_count: usize,
    /// Leaf first, with source paths: only in the detailed form (`--limits`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boundaries: Option<Vec<BoundaryView>>,
    pub governing: GoverningView,
}

pub(super) fn kind(kind: BoundaryKind) -> &'static str {
    match kind {
        BoundaryKind::VirtualMachine => "virtual-machine",
        BoundaryKind::ClusterWorkload => "cluster-workload",
        BoundaryKind::Container => "container",
        BoundaryKind::ServiceManagerSlice => "service-manager-slice",
        BoundaryKind::ServiceManagerScope => "service-manager-scope",
        BoundaryKind::ServiceManagerService => "service-manager-service",
        BoundaryKind::PlainCgroup => "cgroup",
    }
}

pub(super) fn enforcer(enforcer: Enforcer) -> &'static str {
    match enforcer {
        Enforcer::Machine => "machine",
        Enforcer::ClusterAgent => "cluster-agent",
        Enforcer::ServiceManager => "service-manager",
        Enforcer::ContainerRuntime => "container-runtime",
        Enforcer::Envelope => "envelope",
        Enforcer::Unknown => "unknown",
    }
}

pub(super) fn knob(knob: Knob) -> &'static str {
    match knob {
        Knob::MemTotal => "MemTotal",
        Knob::Cores => "cores",
        Knob::MemoryMax => "memory.max",
        Knob::MemoryHigh => "memory.high",
        Knob::CpuMax => "cpu.max",
        Knob::CpusetCpus => "cpuset.cpus.effective",
        Knob::PidsMax => "pids.max",
    }
}

fn resource(resource: Resource) -> &'static str {
    match resource {
        Resource::Memory => "memory",
        Resource::Cpu => "cpu",
        Resource::Pids => "pids",
    }
}

fn unseen(unseen: Unseen) -> Vec<&'static str> {
    [
        (unseen.machine, "the machine's own number is unknown"),
        (unseen.unreadable_level, "a cgroup level could not be read"),
        (
            unseen.virtual_machine,
            "the machine is virtual and its host's limit is invisible",
        ),
        (
            unseen.hidden_ancestors,
            "the levels above the namespace root are hidden",
        ),
        (
            unseen.v1_controller,
            "the controller is held by cgroup v1, which is not parsed",
        ),
        (unseen.cgroup_unseen, "no cgroup level was seen"),
    ]
    .into_iter()
    .filter_map(|(holds, reason)| holds.then_some(reason))
    .collect()
}

fn governed<T: Into<u64> + Copy>(
    governed: Option<Governed<T>>,
    boundaries: &[Boundary],
) -> Option<GovernedView> {
    governed.map(|governed| GovernedView {
        value: governed.value.into(),
        at: match governed.at {
            Level::Machine => "machine".into(),
            Level::Boundary(index) => format!("boundary:{index}"),
        },
        level: match governed.at {
            Level::Machine => "machine",
            Level::Boundary(index) => boundaries
                .get(index)
                .map_or("unknown", |boundary| kind(boundary.kind)),
        },
        enforcer: enforcer(governed.enforcer),
        knob: knob(governed.knob),
        incomplete: governed.incomplete,
        unseen: unseen(governed.unseen),
    })
}

fn boundary(boundary: &Boundary) -> BoundaryView {
    BoundaryView {
        kind: kind(boundary.kind),
        enforcer: enforcer(boundary.enforcer),
        source: boundary.source.display().to_string(),
        writable: boundary.writable,
        memory_max: boundary.memory_max.into(),
        memory_high: boundary.memory_high.into(),
        cpu_quota_millis: boundary.cpu_quota_millis.into(),
        cpuset_cpus: boundary.cpuset_cpus.into(),
        pids_max: boundary.pids_max.into(),
    }
}

impl LimitsView {
    /// The default form: no cgroup path anywhere, including in an unknown membership's reason.
    #[must_use]
    pub fn into_summary(mut self) -> Self {
        self.boundaries = None;
        if self.cgroup == "unknown" {
            self.cgroup_note = Some(UNKNOWN_SUMMARY.into());
        }
        self
    }
}

/// An unknown membership's reason can name a cgroup path; the summary says only where to look.
const UNKNOWN_SUMMARY: &str = "membership could not be resolved (--limits shows why)";

impl From<&LimitChain> for LimitsView {
    /// The full chain with each level's source path: device-local diagnostic detail.
    fn from(chain: &LimitChain) -> Self {
        let (cgroup, cgroup_note) = match &chain.cgroup {
            CgroupState::Unified {
                v1_held,
                ancestors_hidden,
                ..
            } => {
                let mut notes = Vec::new();
                if !v1_held.is_empty() {
                    let held: Vec<_> = v1_held.iter().map(|r| resource(*r)).collect();
                    notes.push(format!(
                        "{} held by cgroup v1 (not parsed)",
                        held.join(", ")
                    ));
                }
                if *ancestors_hidden {
                    notes.push("levels above the namespace root are not visible".into());
                }
                ("unified", (!notes.is_empty()).then(|| notes.join("; ")))
            }
            CgroupState::V1Only => (
                "v1-only",
                Some("boundaries unknown: cgroup v1 is not parsed".into()),
            ),
            CgroupState::Unknown { reason } => ("unknown", Some(reason.clone())),
        };
        Self {
            hard: HardView {
                memory_bytes: chain.hard.memory_bytes,
                cores: chain.hard.cores,
                cores_source: match chain.hard.cores_source {
                    CoresSource::CpuInfo => "cpuinfo",
                    CoresSource::Parallelism => "parallelism",
                    CoresSource::Unknown => "unknown",
                },
                virtual_machine: chain.hard.virtual_machine,
            },
            cgroup,
            cgroup_note,
            boundary_count: chain.boundaries.len(),
            boundaries: Some(chain.boundaries.iter().map(boundary).collect()),
            governing: GoverningView {
                memory: governed(chain.governing.memory, &chain.boundaries),
                cpu_millis: governed(chain.governing.cpu_millis, &chain.boundaries),
                pids: governed(chain.governing.pids, &chain.boundaries),
            },
        }
    }
}

fn incomplete_note(governed: &GovernedView) -> String {
    if governed.incomplete {
        format!(
            "; a tighter limit may exist unseen: {}",
            governed.unseen.join(", ")
        )
    } else {
        String::new()
    }
}

/// A boundary kind as a noun phrase: `service-manager-scope` reads "a service-manager scope".
fn phrase(level: &str) -> String {
    match level {
        "virtual-machine" => "a virtual machine".into(),
        "cluster-workload" => "a cluster workload".into(),
        "container" => "a container".into(),
        "service-manager-slice" => "a service-manager slice".into(),
        "service-manager-scope" => "a service-manager scope".into(),
        "service-manager-service" => "a service-manager service".into(),
        "cgroup" => "a plain cgroup".into(),
        other => other.to_owned(),
    }
}

/// `pids 37439 at a service-manager scope (service-manager)`: where a limit sits, by kind only.
fn sits_at(name: &str, unit: &str, governed: Option<&GovernedView>) -> String {
    governed.map_or_else(
        || format!("{name} unknown"),
        |governed| {
            let place = match governed.level {
                "machine" => "the machine".to_owned(),
                level => format!("{} ({})", phrase(level), governed.enforcer),
            };
            format!(
                "{name} {}{unit} at {place}{}",
                governed.value,
                incomplete_note(governed)
            )
        },
    )
}

fn governed_line(name: &str, unit: &str, governed: Option<&GovernedView>) -> String {
    governed.map_or_else(
        || format!("{name} unknown"),
        |governed| {
            format!(
                "{name} {}{unit} at {} ({}, {}){}",
                governed.value,
                governed.at,
                governed.knob,
                governed.enforcer,
                incomplete_note(governed)
            )
        },
    )
}

impl LimitsView {
    /// The indented lines `epr device status` prints under the capacity line: one in the
    /// summary form, the whole chain in the detailed form.
    pub(super) fn lines(&self) -> Vec<String> {
        let hard = &self.hard;
        let machine = match hard.virtual_machine {
            Some(true) => "virtual machine: the host's limit is invisible",
            Some(false) => "not virtual",
            None => "virtual or not unknown",
        };
        let memory = hard
            .memory_bytes
            .map_or_else(|| "unknown".into(), |bytes| format!("{bytes} bytes"));
        let cores = hard
            .cores
            .map_or_else(|| "unknown".into(), |cores| cores.to_string());
        let cgroup = format!(
            "cgroup {}{}",
            self.cgroup,
            self.cgroup_note
                .as_deref()
                .map_or_else(String::new, |note| format!(": {note}"))
        );
        let governing = &self.governing;
        let Some(boundaries) = &self.boundaries else {
            return vec![format!(
                "  limits: {} · {} · {} · machine {memory}, {cores} cores, {machine} · {cgroup} · {} boundaries (--limits for the chain)",
                sits_at("memory", " bytes", governing.memory.as_ref()),
                sits_at("cpu", " millis", governing.cpu_millis.as_ref()),
                sits_at("pids", "", governing.pids.as_ref()),
                self.boundary_count,
            )];
        };
        let mut lines = vec![
            format!(
                "  hard (reported by the kernel; {machine}): memory {memory} · {cores} cores ({})",
                hard.cores_source,
            ),
            format!("  {cgroup}"),
        ];
        for (index, boundary) in boundaries.iter().enumerate() {
            lines.push(format!(
                "  boundary:{index} {} by {} at {} · writable {} · memory.max {} · memory.high {} · cpu {} millis · cpuset {} cpus · pids {}",
                boundary.kind,
                boundary.enforcer,
                boundary.source,
                boundary
                    .writable
                    .map_or_else(|| "unknown".into(), |writable| writable.to_string()),
                boundary.memory_max,
                boundary.memory_high,
                boundary.cpu_quota_millis,
                boundary.cpuset_cpus,
                boundary.pids_max,
            ));
        }
        lines.push(format!(
            "  governing: {} · {} · {}",
            governed_line("memory", " bytes", governing.memory.as_ref()),
            governed_line("cpu", " millis", governing.cpu_millis.as_ref()),
            governed_line("pids", "", governing.pids.as_ref()),
        ));
        lines
    }
}
