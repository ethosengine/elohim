//! The words an admission answer is said in, shared by every caller that renders one.
//!
//! `epr device admit` (a question about a hypothetical run) and `ark task run`'s shadow line (a
//! run that is about to start) say the same answer, so they say it in the same words: a limit is
//! named by its kernel file, its enforcer and the kind of level it sits at, never by its cgroup
//! path; the machine's own size is "this device's own size", nobody's rule
//! ([`Owner::limit_owner`] is `None` there); and the two memory measures are labelled apart,
//! "in use (MemTotal less MemAvailable)" where the machine governs and "in use (working set)" at a
//! cgroup level, because their figures are not comparable.
//!
//! Pure: every function here formats what it is handed. Nothing here reads a file, and nothing
//! here names a path, a process or a host.

use crate::{
    admission::{Owner, Refusal, RefusalKind, Sizing, UnknownWhat, Unsized},
    limits::{BoundaryKind, Enforcer, Knob, Level, LimitChain, Resource},
    share::LimitRef,
};

/// A boundary's kind, as a stable word.
pub fn boundary_kind(kind: BoundaryKind) -> &'static str {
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

/// An enforcer, as a stable word.
pub fn enforcer(enforcer: Enforcer) -> &'static str {
    match enforcer {
        Enforcer::Machine => "machine",
        Enforcer::ClusterAgent => "cluster-agent",
        Enforcer::ServiceManager => "service-manager",
        Enforcer::ContainerRuntime => "container-runtime",
        Enforcer::Envelope => "envelope",
        Enforcer::Unknown => "unknown",
    }
}

/// A kernel file, by its own name.
pub fn knob(knob: Knob) -> &'static str {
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

/// A resource as an answer names it. Kernel tasks are processes and their threads, which is what
/// `pids.max` counts, so the word is "tasks".
pub fn resource(resource: Resource) -> &'static str {
    match resource {
        Resource::Memory => "memory",
        Resource::Cpu => "cpu",
        Resource::Pids => "tasks",
    }
}

/// An amount of one resource, with its unit.
pub fn amount(resource: Resource, value: u64) -> String {
    match resource {
        Resource::Memory => format!("{value} bytes"),
        Resource::Cpu => format!("{value} millis"),
        Resource::Pids => format!("{value} tasks"),
    }
}

/// The level a limit sits at, by its kind.
pub fn level(chain: &LimitChain, at: Level) -> &'static str {
    match at {
        Level::Machine => "the machine",
        Level::Boundary(index) => chain
            .boundaries
            .get(index)
            .map_or("a boundary", |boundary| boundary_kind(boundary.kind)),
    }
}

/// A limit: its kernel file, and its enforcer and level, or the device's own size when the
/// machine itself governs (physics, never "by" anyone).
pub fn limit(chain: &LimitChain, of: &LimitRef) -> String {
    if of.enforcer == Enforcer::Machine {
        return format!("{}: this device's own size", knob(of.knob));
    }
    format!(
        "{} by {} at {}",
        knob(of.knob),
        enforcer(of.enforcer),
        level(chain, of.at)
    )
}

/// Whose limit an answer was measured against.
pub fn owner(chain: &LimitChain, owner: &Owner) -> String {
    match owner {
        Owner::Governing(of) => limit(chain, of),
        Owner::Share { share: None, .. } => "no share declared".to_owned(),
        Owner::Share {
            share: Some(share), ..
        } if share.get() == 0 => "the declared share is 0/1000".to_owned(),
        Owner::Share {
            share: Some(share),
            of: Some(of),
        } => format!(
            "this device's share {}/1000 of {}",
            share.get(),
            limit(chain, of)
        ),
        Owner::Share {
            share: Some(share),
            of: None,
        } => format!(
            "this device's share {}/1000 of an unknown limit",
            share.get()
        ),
    }
}

/// What was in use against a limit, labelled by the measure it was read with.
pub fn in_use(resource: Resource, owner: &Owner, used: Option<u64>) -> String {
    match (resource, owner, used) {
        (Resource::Cpu, _, _) => "load not compared".to_owned(),
        // The two memory measures differ; each figure says which it is.
        (Resource::Memory, Owner::Governing(of), Some(used)) if of.at == Level::Machine => format!(
            "in use (MemTotal less MemAvailable) {}",
            amount(resource, used)
        ),
        (Resource::Memory, Owner::Governing(_), Some(used)) => {
            format!("in use (working set) {}", amount(resource, used))
        }
        // Against a share, the figure is what carried work uses.
        (_, Owner::Share { .. }, Some(used)) => {
            format!("in use by carried work {}", amount(resource, used))
        }
        (_, _, Some(used)) => format!("in use {}", amount(resource, used)),
        (_, _, None) => "in use unknown".to_owned(),
    }
}

/// One admitted resource.
pub fn sizing(chain: &LimitChain, resource: Resource, sizing: &Sizing) -> String {
    let name = self::resource(resource);
    match sizing {
        Sizing::Sized {
            limit,
            owner,
            in_use,
            incomplete,
        } => format!(
            "{name}: fits — limit {} ({}); {}{}",
            amount(resource, *limit),
            self::owner(chain, owner),
            self::in_use(resource, owner, *in_use),
            if *incomplete {
                "; a tighter limit may exist unseen"
            } else {
                ""
            }
        ),
        Sizing::Unsized(Unsized::NotRequested) => format!("{name}: not requested"),
        Sizing::Unsized(Unsized::LimitUnknown) => {
            format!("{name}: admitted unsized — the limit is unknown")
        }
        Sizing::Unsized(Unsized::UseUnknown { limit, owner }) => format!(
            "{name}: admitted unsized — limit {} ({}); in use unknown",
            amount(resource, *limit),
            self::owner(chain, owner)
        ),
    }
}

/// Why a resource was refused, in a few words.
pub fn refusal_kind(kind: RefusalKind) -> &'static str {
    match kind {
        RefusalKind::NeverFits => "never fits",
        RefusalKind::DoesNotFitNow => "does not fit now",
        RefusalKind::NothingOffered => "nothing offered",
        RefusalKind::Unknown(UnknownWhat::Limit) => "unknown: the limit",
        RefusalKind::Unknown(UnknownWhat::Incomplete) => {
            "unknown: a tighter limit may exist unseen"
        }
        RefusalKind::Unknown(UnknownWhat::Use) => "unknown: what is in use",
        RefusalKind::Unknown(UnknownWhat::CarriedUse) => "unknown: what carried work already uses",
        RefusalKind::Unknown(UnknownWhat::Request) => "unknown: the run requests nothing",
    }
}

/// One refused resource: why, what was asked, the limit and whose it is, and what was in use.
pub fn refusal(chain: &LimitChain, refusal: &Refusal) -> String {
    let resource = refusal.resource;
    format!(
        "{}: {} — requested {}; limit {} ({}); {}",
        self::resource(resource),
        refusal_kind(refusal.kind),
        refusal
            .requested
            .map_or("nothing".to_owned(), |value| amount(resource, value)),
        refusal
            .limit
            .map_or("unknown".to_owned(), |value| amount(resource, value)),
        owner(chain, &refusal.owner),
        in_use(resource, &refusal.owner, refusal.in_use)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::{CgroupState, CoresSource, Governing, Hard};

    fn chain() -> LimitChain {
        LimitChain {
            hard: Hard {
                memory_bytes: None,
                cores: None,
                cores_source: CoresSource::Unknown,
                virtual_machine: None,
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

    #[test]
    fn the_machines_own_size_is_nobodys_rule_and_a_cgroup_limit_names_its_enforcer() {
        let chain = chain();
        let machine = LimitRef {
            enforcer: Enforcer::Machine,
            knob: Knob::MemTotal,
            at: Level::Machine,
        };
        assert_eq!(limit(&chain, &machine), "MemTotal: this device's own size");
        let scope = LimitRef {
            enforcer: Enforcer::ServiceManager,
            knob: Knob::MemoryMax,
            at: Level::Boundary(7),
        };
        // An index past the chain is "a boundary", never a path.
        assert_eq!(
            limit(&chain, &scope),
            "memory.max by service-manager at a boundary"
        );
    }

    #[test]
    fn the_two_memory_measures_are_labelled_apart() {
        let at = |at| {
            Owner::Governing(LimitRef {
                enforcer: Enforcer::Machine,
                knob: Knob::MemTotal,
                at,
            })
        };
        assert_eq!(
            in_use(Resource::Memory, &at(Level::Machine), Some(4)),
            "in use (MemTotal less MemAvailable) 4 bytes"
        );
        assert_eq!(
            in_use(Resource::Memory, &at(Level::Boundary(0)), Some(4)),
            "in use (working set) 4 bytes"
        );
        assert_eq!(
            in_use(Resource::Cpu, &at(Level::Machine), Some(4)),
            "load not compared"
        );
    }
}
