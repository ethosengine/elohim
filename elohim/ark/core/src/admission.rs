//! Admission: whether one run's request fits this device now, and if not, whose limit refuses it.
//!
//! A request is the envelope's quota shape for one run: memory bytes, processor time in
//! thousandths of a core, and a count of kernel tasks (processes and their threads, as `pids.max`
//! counts them), each optional. [`admit`] answers it against the
//! limit chain's [`Governing`] answer, the device's [`Offer`] to carried work, and what is in use
//! now. It is pure: every input is read elsewhere and handed in.
//!
//! Two origins are answered differently:
//!
//! - **Own work** ([`Origin::StewardsOwn`], the device's own steward's runs) is measured against the governing limit. An
//!   unknown limit or an unknown use does not refuse it: the resource is admitted unsized, and the
//!   answer names what was unknown. A run that declares nothing is admitted unsized.
//! - **Carried work** ([`Origin::CarriedForOthers`], runs carried for others) is measured against the offer, and must also fit
//!   the device's remaining headroom under the governing limit. Anything the decision needs that
//!   is unknown refuses it, naming what: the offer for a requested resource, the use, an offer
//!   whose governing limit may hide a tighter one, or the request itself. No share declared, or a
//!   share of zero, refuses it as nothing offered; neither ever affects own work.
//!
//! Memory and processes are checked against what is free (`limit - in use`). Processor time is
//! checked against the limit or the offer only, never against current load: load moves faster
//! than any answer here and the kernel's own scheduling shares it.
//!
//! A request larger than the limit itself never fits, whatever is in use, and is refused for both
//! origins as [`RefusalKind::NeverFits`], distinct from [`RefusalKind::DoesNotFitNow`].
//!
//! **A request reserves nothing.** There is no ledger: an answer is a reading of one moment.
//! Two runs admitted together can jointly exceed the limit, because neither answer saw the other.
//! Enforcement, a later slice, is what bounds that; this answer only declines what cannot fit.
//!
//! **Origin is never the requester's word.** Own work is the permissive side, so a caller that
//! starts a run on an answer from here must derive the origin from the run's provenance (the
//! carry grant it holds, the sibling whose gate it draws) and never from a flag, an environment
//! variable or the requester's own message. A run that holds a carry grant, or was drawn for a
//! sibling, cannot be asked as [`Origin::StewardsOwn`]. This module cannot check that (it sees no
//! grant), so it is a precondition on every such caller; the type only makes the choice explicit:
//! [`Origin`] has no `Default` and converts from nothing. A read-only question about a
//! hypothetical run (`epr device admit`) decides nothing and starts nothing, so its flag is not
//! bound by this; it says which origin it asked as.
//!
//! Every refusal carries its owner ([`Owner`]): the governing limit with its enforcer, level and
//! kernel file, or the device's own declared share. The type has no way to say a refusal without
//! one. Like the chain and the offer, nothing here is `Serialize` and nothing here crosses a
//! device: levels and values are device-private, and a caller that reports a refusal elsewhere
//! chooses what of it to say.
//!
//! The owner maps onto the compute vocabulary's [`LimitOwner`] ([`Owner::limit_owner`]) where this
//! code can say whose line it is, and to nothing where the limit is physics or of unknown will
//! (the machine's own size is nobody's veto), rather than producing its `Refusal`: that type is serialized, has no place for the enforcer, level or
//! values, and its free-text message is where device-private numbers would leak.

use crate::{
    limits::{Enforcer, Governed, Governing, Resource},
    manifest::ResourceQuota,
    share::{LimitRef, Offer, Offered, Share},
    LimitOwner,
};

/// Whose run this is. The caller says which, every time: there is no `Default` and no conversion
/// from a flag, because [`Origin::StewardsOwn`] is the permissive side and must never be reached
/// by omission. See the module documentation for where a caller that starts a run takes it from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The device's own steward's work: measured against the governing limit, unknowns admitted
    /// unsized. Never a run that holds a carry grant or was drawn for a sibling.
    StewardsOwn,
    /// Work carried for others, under the device's declared offer: any unknown refuses it.
    CarriedForOthers,
}

/// One run's request: what it says it needs, each resource optional. Disk is not admitted here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// Memory, in bytes.
    pub memory_bytes: Option<u64>,
    /// Processor time, in thousandths of a core.
    pub cpu_millis: Option<u32>,
    /// Kernel tasks: processes and their threads, as `pids.max` counts them.
    pub pids: Option<u32>,
}

impl Request {
    /// The request a manifest's quota states. Its disk field is not admitted here.
    pub fn from_quota(quota: &ResourceQuota) -> Self {
        Self {
            memory_bytes: quota.memory_bytes,
            cpu_millis: quota.cpu_millis,
            pids: quota.pids,
        }
    }

    /// True when the run declares nothing.
    pub fn is_empty(&self) -> bool {
        self.memory_bytes.is_none() && self.cpu_millis.is_none() && self.pids.is_none()
    }

    fn get(&self, resource: Resource) -> Option<u64> {
        match resource {
            Resource::Memory => self.memory_bytes,
            Resource::Cpu => self.cpu_millis.map(u64::from),
            Resource::Pids => self.pids.map(u64::from),
        }
    }
}

/// What is in use, at the level a limit governs. `None` is unknown, never zero; the default is
/// unknown for both. Processor load is deliberately absent: it is never an input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Memory in use, in bytes.
    pub memory_bytes: Option<u64>,
    /// Kernel tasks (processes and their threads) in use.
    pub pids: Option<u32>,
}

impl Usage {
    fn get(&self, resource: Resource) -> Option<u64> {
        match resource {
            Resource::Memory => self.memory_bytes,
            Resource::Pids => self.pids.map(u64::from),
            Resource::Cpu => None,
        }
    }
}

/// What is in use now: by everything under the governing limit, and by carried work alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InUse {
    /// Everything at the governing level, the device's own work and carried work together.
    pub device: Usage,
    /// Carried work alone, measured against the offer. Unknown refuses carried work.
    pub carried: Usage,
}

/// Whose limit an answer was measured against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// The governing limit: its enforcer, kernel file and level.
    Governing(LimitRef),
    /// The device's own declared share for carried work, and the limit it is a share of when
    /// that is known. `share` is `None` when no share is declared.
    Share {
        /// The declared share.
        share: Option<Share>,
        /// The limit it is a share of.
        of: Option<LimitRef>,
    },
}

impl Owner {
    /// The compute vocabulary's owner, when this code can say whose line it is; `None` when the
    /// limit is nobody's will that it can name.
    ///
    /// [`LimitOwner`] exists so that a person's own line is never read as an operator overriding
    /// them. The converse holds too: a limit nobody set must never be read as an operator's veto.
    ///
    /// - The device's declared share is the steward's own line: [`LimitOwner::SelfLimit`].
    /// - A limit the machine itself enforces ([`Enforcer::Machine`]) is physics, the device's own
    ///   size: `None`. On a person's own device their RAM is neither their rule nor an operator's.
    /// - A limit a service manager enforces: `None`. The steward may have set it on their own
    ///   machine (a user scope, a slice they wrote), and nothing sensed tells who wrote it, so
    ///   this code must not assert an operator.
    /// - A limit a cluster agent or a container runtime enforces: [`LimitOwner::Operator`]. The
    ///   level is run by someone else's orchestration, outside the device's own steward.
    /// - The envelope's own level and an unknown enforcer: `None`, for the same reason as the
    ///   service manager: nothing here says whose will it carries.
    ///
    /// A consumer that renders `None` must not word it as anyone's rule or veto: say the device's
    /// own size for the machine, and name the enforcer and level for the rest.
    pub fn limit_owner(&self) -> Option<LimitOwner> {
        match self {
            Self::Share { .. } => Some(LimitOwner::SelfLimit),
            Self::Governing(of) => match of.enforcer {
                Enforcer::ClusterAgent | Enforcer::ContainerRuntime => Some(LimitOwner::Operator),
                Enforcer::Machine
                | Enforcer::ServiceManager
                | Enforcer::Envelope
                | Enforcer::Unknown => None,
            },
        }
    }
}

/// What was unknown, when an unknown refused carried work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnknownWhat {
    /// The limit (for carried work, the offer of this resource).
    Limit,
    /// The governing limit may hide a tighter one unseen: what is unknown is the governing chain
    /// above it, so the refusal's owner is that governing limit, never the device's share.
    Incomplete,
    /// What is in use under the governing limit.
    Use,
    /// What carried work already uses of the offer.
    CarriedUse,
    /// The run declared nothing, so there is nothing to measure against the offer.
    Request,
}

/// Why a request was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalKind {
    /// Larger than the limit itself: it would not fit with nothing else running.
    NeverFits,
    /// Within the limit, but not within what is free now.
    DoesNotFitNow,
    /// Carried work, and the device offers nothing: no share declared, or a share of zero
    /// ([`Owner::Share`] says which).
    NothingOffered,
    /// Carried work, and something the decision needs is unknown.
    Unknown(UnknownWhat),
}

/// One refused resource. The owner is a required field: a refusal cannot be built without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The resource refused.
    pub resource: Resource,
    /// Why.
    pub kind: RefusalKind,
    /// Whose limit refused it.
    pub owner: Owner,
    /// The limit honoured, in the resource's unit; `None` when it is unknown.
    pub limit: Option<u64>,
    /// What was in use against that limit; `None` when unknown or not compared (processor time).
    pub in_use: Option<u64>,
    /// What was requested; `None` when the run declared nothing for this resource.
    pub requested: Option<u64>,
}

/// One or more refusals; never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusals {
    first: Refusal,
    rest: Vec<Refusal>,
}

impl Refusals {
    fn from_vec(mut refusals: Vec<Refusal>) -> Option<Self> {
        if refusals.is_empty() {
            return None;
        }
        let first = refusals.remove(0);
        Some(Self {
            first,
            rest: refusals,
        })
    }

    /// Each refusal, in resource order (memory, processor time, processes).
    pub fn iter(&self) -> impl Iterator<Item = &Refusal> {
        std::iter::once(&self.first).chain(self.rest.iter())
    }

    /// The first refusal.
    pub fn first(&self) -> &Refusal {
        &self.first
    }
}

/// Why an admitted resource is unsized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsized {
    /// The run requested nothing of this resource.
    NotRequested,
    /// Own work, and the governing limit is unknown.
    LimitUnknown,
    /// Own work, and what is in use under the limit is unknown.
    UseUnknown {
        /// The limit that was known.
        limit: u64,
        /// Whose it is.
        owner: Owner,
    },
}

/// How one admitted resource was measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sizing {
    /// Measured and fits.
    Sized {
        /// The limit it was measured against (for carried work, the offer).
        limit: u64,
        /// Whose limit.
        owner: Owner,
        /// What was in use against it; `None` for processor time, never compared to load.
        in_use: Option<u64>,
        /// The governing limit may hide a tighter one unseen (own work only; carried work is
        /// refused on it).
        incomplete: bool,
    },
    /// Admitted without being measured, and why.
    Unsized(Unsized),
}

/// An admitted request, resource by resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Admitted {
    /// Whose run.
    pub origin: Origin,
    /// Memory.
    pub memory: Sizing,
    /// Processor time.
    pub cpu: Sizing,
    /// Processes.
    pub pids: Sizing,
}

/// The answer to one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It fits now. Nothing is reserved.
    Admitted(Admitted),
    /// It does not, and each refusal says whose limit.
    Refused(Refusals),
}

const RESOURCES: [Resource; 3] = [Resource::Memory, Resource::Cpu, Resource::Pids];

/// Whether `request` fits now. Pure; reserves nothing. See the module documentation for the rules.
pub fn admit(
    governing: &Governing,
    offer: &Offer,
    in_use: &InUse,
    origin: Origin,
    request: &Request,
) -> Answer {
    let refusals = match origin {
        Origin::StewardsOwn => RESOURCES
            .iter()
            .filter_map(|&resource| own(governing, in_use, request, resource).err())
            .collect(),
        Origin::CarriedForOthers => carried_refusals(governing, offer, in_use, request),
    };
    match Refusals::from_vec(refusals) {
        Some(refusals) => Answer::Refused(refusals),
        None => {
            let sizing = |resource| {
                match origin {
                    Origin::StewardsOwn => own(governing, in_use, request, resource),
                    Origin::CarriedForOthers => {
                        carried(governing, offer, in_use, request, resource)
                    }
                }
                // Every resource was answered without a refusal just above.
                .unwrap_or(Sizing::Unsized(Unsized::NotRequested))
            };
            Answer::Admitted(Admitted {
                origin,
                memory: sizing(Resource::Memory),
                cpu: sizing(Resource::Cpu),
                pids: sizing(Resource::Pids),
            })
        }
    }
}

/// The governing limit of one resource, widened to `u64`, with its reference.
fn governed(governing: &Governing, resource: Resource) -> Option<(u64, LimitRef, bool)> {
    fn widen<T: Copy + Into<u64>>(g: Governed<T>) -> (u64, LimitRef, bool) {
        (
            g.value.into(),
            LimitRef {
                enforcer: g.enforcer,
                knob: g.knob,
                at: g.at,
            },
            g.incomplete,
        )
    }
    match resource {
        Resource::Memory => governing.memory.map(widen),
        Resource::Cpu => governing.cpu_millis.map(widen),
        Resource::Pids => governing.pids.map(widen),
    }
}

/// The offer of one resource, widened to `u64`.
fn offered(offer: &Offer, resource: Resource) -> Option<Offered<u64>> {
    fn widen<T: Copy + Into<u64>>(o: Offered<T>) -> Offered<u64> {
        Offered {
            value: o.value.into(),
            incomplete: o.incomplete,
            of: o.of,
        }
    }
    match resource {
        Resource::Memory => offer.memory_bytes.map(widen),
        Resource::Cpu => offer.cpu_millis.map(widen),
        Resource::Pids => offer.pids.map(widen),
    }
}

/// Own work, one resource: measured against the governing limit; unknowns admit it unsized.
fn own(
    governing: &Governing,
    in_use: &InUse,
    request: &Request,
    resource: Resource,
) -> Result<Sizing, Refusal> {
    let Some(requested) = request.get(resource) else {
        return Ok(Sizing::Unsized(Unsized::NotRequested));
    };
    let Some((limit, of, incomplete)) = governed(governing, resource) else {
        return Ok(Sizing::Unsized(Unsized::LimitUnknown));
    };
    let owner = Owner::Governing(of);
    let used = in_use.device.get(resource);
    let refuse = |kind| Refusal {
        resource,
        kind,
        owner,
        limit: Some(limit),
        in_use: used,
        requested: Some(requested),
    };
    if requested > limit {
        return Err(refuse(RefusalKind::NeverFits));
    }
    if resource == Resource::Cpu {
        return Ok(Sizing::Sized {
            limit,
            owner,
            in_use: None,
            incomplete,
        });
    }
    let Some(used) = used else {
        return Ok(Sizing::Unsized(Unsized::UseUnknown { limit, owner }));
    };
    if requested > limit.saturating_sub(used) {
        return Err(refuse(RefusalKind::DoesNotFitNow));
    }
    Ok(Sizing::Sized {
        limit,
        owner,
        in_use: Some(used),
        incomplete,
    })
}

/// Carried work, every resource it must answer for.
fn carried_refusals(
    governing: &Governing,
    offer: &Offer,
    in_use: &InUse,
    request: &Request,
) -> Vec<Refusal> {
    let nothing_offered = offer.share.is_none_or(|share| share.get() == 0);
    if nothing_offered || request.is_empty() {
        // Nothing offered, or nothing asked: every resource it names, else all three.
        let named: Vec<Resource> = if request.is_empty() {
            RESOURCES.to_vec()
        } else {
            RESOURCES
                .into_iter()
                .filter(|&resource| request.get(resource).is_some())
                .collect()
        };
        let kind = if nothing_offered {
            RefusalKind::NothingOffered
        } else {
            RefusalKind::Unknown(UnknownWhat::Request)
        };
        return named
            .into_iter()
            .map(|resource| {
                let offered = offered(offer, resource);
                Refusal {
                    resource,
                    kind,
                    owner: Owner::Share {
                        share: offer.share,
                        of: offered.and_then(|o| o.of),
                    },
                    limit: offered.map(|o| o.value),
                    in_use: in_use.carried.get(resource),
                    requested: request.get(resource),
                }
            })
            .collect();
    }
    RESOURCES
        .iter()
        .filter_map(|&resource| carried(governing, offer, in_use, request, resource).err())
        .collect()
}

/// Carried work, one resource: within the offer, and within the device's headroom under the
/// governing limit. Any unknown the decision needs refuses it. Never-fits is checked before the
/// incomplete flag, because it is certain whatever may be unseen.
///
/// Called only with a non-zero share (see [`carried_refusals`]), where the offer exists exactly
/// when the governing limit does, is no larger, and is incomplete exactly when it is
/// ([`crate::share::offer`]; pinned by
/// `a_non_zero_share_offers_exactly_where_a_limit_governs_and_never_more`). So the offer is checked
/// once, and the governing limit's own never-fits and incomplete answers cannot differ from it.
fn carried(
    governing: &Governing,
    offer: &Offer,
    in_use: &InUse,
    request: &Request,
    resource: Resource,
) -> Result<Sizing, Refusal> {
    let offered = offered(offer, resource);
    let governed = governed(governing, resource);
    debug_assert!(
        offered.is_some() == governed.is_some(),
        "a non-zero share offers exactly where a limit governs"
    );
    debug_assert!(
        offered
            .zip(governed)
            .is_none_or(|(offered, (limit, _, incomplete))| {
                offered.value <= limit && offered.incomplete == incomplete
            }),
        "an offer is never larger than its limit and is incomplete exactly when it is"
    );
    carried_checked(governing, offer, in_use, request, resource)
}

/// [`carried`] without its debug assertions: what a release build answers. An offer that breaks
/// the invariants those assertions state is refused as an unknown limit, never admitted, so a
/// release build never admits more than a debug build.
fn carried_checked(
    governing: &Governing,
    offer: &Offer,
    in_use: &InUse,
    request: &Request,
    resource: Resource,
) -> Result<Sizing, Refusal> {
    let Some(requested) = request.get(resource) else {
        return Ok(Sizing::Unsized(Unsized::NotRequested));
    };
    let offered = offered(offer, resource);
    let share_owner = Owner::Share {
        share: offer.share,
        of: offered.and_then(|o| o.of),
    };
    let carried_use = in_use.carried.get(resource);
    let refuse = |kind, owner, limit: Option<u64>, used: Option<u64>| Refusal {
        resource,
        kind,
        owner,
        limit,
        in_use: used,
        requested: Some(requested),
    };
    let (offered, (limit, of, incomplete)) = match (offered, governed(governing, resource)) {
        (Some(offered), Some(governed)) => (offered, governed),
        _ => {
            return Err(refuse(
                RefusalKind::Unknown(UnknownWhat::Limit),
                share_owner,
                None,
                carried_use,
            ));
        }
    };
    let governing_owner = Owner::Governing(of);
    let device_use = in_use.device.get(resource);
    if offered.value > limit || offered.incomplete != incomplete {
        // The offer is not what a share of this limit can be: what governs carried work here is
        // not known, so nothing is admitted on it, in any build.
        return Err(refuse(
            RefusalKind::Unknown(UnknownWhat::Limit),
            governing_owner,
            Some(limit),
            device_use,
        ));
    }
    let share_refusal = |kind, used| refuse(kind, share_owner, Some(offered.value), used);
    if requested > offered.value {
        return Err(share_refusal(RefusalKind::NeverFits, carried_use));
    }
    if incomplete {
        // What is unknown is the governing chain above the limit seen, not the device's share.
        return Err(refuse(
            RefusalKind::Unknown(UnknownWhat::Incomplete),
            governing_owner,
            Some(limit),
            device_use,
        ));
    }
    if resource == Resource::Cpu {
        return Ok(Sizing::Sized {
            limit: offered.value,
            owner: share_owner,
            in_use: None,
            incomplete: false,
        });
    }
    let Some(carried_use) = carried_use else {
        return Err(share_refusal(
            RefusalKind::Unknown(UnknownWhat::CarriedUse),
            None,
        ));
    };
    if requested > offered.value.saturating_sub(carried_use) {
        return Err(share_refusal(RefusalKind::DoesNotFitNow, Some(carried_use)));
    }
    let Some(device_use) = device_use else {
        return Err(refuse(
            RefusalKind::Unknown(UnknownWhat::Use),
            governing_owner,
            Some(limit),
            None,
        ));
    };
    if requested > limit.saturating_sub(device_use) {
        return Err(refuse(
            RefusalKind::DoesNotFitNow,
            governing_owner,
            Some(limit),
            Some(device_use),
        ));
    }
    Ok(Sizing::Sized {
        limit: offered.value,
        owner: share_owner,
        in_use: Some(carried_use),
        incomplete: false,
    })
}

/// Memory in use on a machine that governs memory itself: `MemTotal - MemAvailable` from
/// `/proc/meminfo`, labelled as that and never as a working set ([`cgroup_memory_in_use`] is the
/// other, different measure). `None` when either is absent or unparsable, or `MemAvailable` exceeds
/// `MemTotal`.
pub fn machine_memory_in_use(meminfo: &str) -> Option<u64> {
    let field = |name: &str| {
        meminfo.lines().find_map(|line| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            let kib = rest.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()?;
            kib.checked_mul(1024)
        })
    };
    field("MemTotal")?.checked_sub(field("MemAvailable")?)
}

/// A cgroup `*.current` file (`memory.current`, `pids.current`): one decimal number.
pub fn parse_current(text: &str) -> Option<u64> {
    text.trim().parse().ok()
}

/// Memory in use at a cgroup level that governs memory: its working set, `memory.current` minus
/// the `inactive_file` line of `memory.stat` read at the same level.
///
/// `memory.current` counts page cache the kernel reclaims before it refuses an allocation, so it
/// would refuse a run the kernel would make room for. Inactive file pages are the cache the
/// kernel reclaims first; active file pages are counted as in use, which errs toward refusing.
///
/// This is not the machine's measure ([`machine_memory_in_use`], `MemTotal - MemAvailable`).
/// `MemAvailable` is the kernel's estimate of what it could make available without swapping:
/// free memory less its reserves, plus the part of all file cache and reclaimable slab it expects
/// to reclaim. The working set subtracts inactive file pages only. Both leave some reclaimable
/// cache out; they are different measures, and a figure from one is not comparable with the
/// other. A reader labels the cgroup figure "in use (working set)" and the machine's "in use
/// (MemTotal less MemAvailable)".
///
/// `None` when either file is unparsable or `memory.stat` has no `inactive_file`: unknown, never
/// `memory.current` alone. The two files are read one after the other, so an `inactive_file`
/// above `memory.current` is a torn reading: what is in use is unknown (`None`), never zero.
pub fn cgroup_memory_in_use(memory_current: &str, memory_stat: &str) -> Option<u64> {
    let current = parse_current(memory_current)?;
    let inactive_file = memory_stat.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        if fields.next()? != "inactive_file" {
            return None;
        }
        fields.next()?.parse::<u64>().ok()
    })?;
    current.checked_sub(inactive_file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::{Enforcer, Knob, Level, Unseen};

    const MEM: (u64, u64, u64) = (1_000, 600, 100); // limit, device use, carried use
    const CPU: u64 = 2_000;
    const PIDS: (u64, u64, u64) = (100, 40, 10);

    fn governed<T>(value: T, knob: Knob, incomplete: bool) -> Governed<T> {
        Governed {
            value,
            at: Level::Boundary(0),
            enforcer: Enforcer::ServiceManager,
            knob,
            incomplete,
            unseen: Unseen {
                hidden_ancestors: incomplete,
                ..Unseen::default()
            },
        }
    }

    fn governing() -> Governing {
        Governing {
            memory: Some(governed(MEM.0, Knob::MemoryMax, false)),
            cpu_millis: Some(governed(CPU as u32, Knob::CpuMax, false)),
            pids: Some(governed(PIDS.0 as u32, Knob::PidsMax, false)),
        }
    }

    fn in_use() -> InUse {
        InUse {
            device: Usage {
                memory_bytes: Some(MEM.1),
                pids: Some(PIDS.1 as u32),
            },
            carried: Usage {
                memory_bytes: Some(MEM.2),
                pids: Some(PIDS.2 as u32),
            },
        }
    }

    fn half() -> Option<Share> {
        Some(Share::per_mille(500).unwrap())
    }

    fn request(resource: Resource, value: u64) -> Request {
        let mut request = Request::default();
        match resource {
            Resource::Memory => request.memory_bytes = Some(value),
            Resource::Cpu => request.cpu_millis = Some(u32::try_from(value).unwrap()),
            Resource::Pids => request.pids = Some(u32::try_from(value).unwrap()),
        }
        request
    }

    fn sizing(admitted: &Admitted, resource: Resource) -> Sizing {
        match resource {
            Resource::Memory => admitted.memory,
            Resource::Cpu => admitted.cpu,
            Resource::Pids => admitted.pids,
        }
    }

    fn limit_ref(governing: &Governing, resource: Resource) -> LimitRef {
        let (enforcer, knob, at) = match resource {
            Resource::Memory => governing.memory.map(|g| (g.enforcer, g.knob, g.at)),
            Resource::Cpu => governing.cpu_millis.map(|g| (g.enforcer, g.knob, g.at)),
            Resource::Pids => governing.pids.map(|g| (g.enforcer, g.knob, g.at)),
        }
        .unwrap();
        LimitRef { enforcer, knob, at }
    }

    /// The cases of the table, each a change to the inputs.
    #[derive(Clone, Copy, Debug)]
    enum Case {
        Fits,
        DoesNotFitNow,
        NeverFits,
        LimitUnknown,
        UseUnknown,
        CarriedUseUnknown,
        Incomplete,
        NoShare,
        ShareZero,
    }

    /// What the table expects.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Expect {
        Sized { incomplete: bool },
        Unsized(Unsized),
        Refused(RefusalKind, Option<LimitOwner>),
    }

    /// The request a case makes of a resource, for an origin.
    fn amount(origin: Origin, resource: Resource, case: Case) -> u64 {
        let (limit, device, carried) = match resource {
            Resource::Memory => MEM,
            Resource::Cpu => (CPU, 0, 0),
            Resource::Pids => PIDS,
        };
        let offer = limit / 2;
        match (origin, case) {
            (Origin::StewardsOwn, Case::NeverFits) => limit + 1,
            (Origin::CarriedForOthers, Case::NeverFits) => offer + 1,
            // Processor time is never measured against load: its "now" is its limit.
            (Origin::StewardsOwn, Case::DoesNotFitNow) if resource == Resource::Cpu => limit,
            (Origin::CarriedForOthers, Case::DoesNotFitNow) if resource == Resource::Cpu => offer,
            (Origin::StewardsOwn, Case::DoesNotFitNow) => limit - device + 1,
            (Origin::CarriedForOthers, Case::DoesNotFitNow) => offer - carried + 1,
            (Origin::StewardsOwn, _) => (limit - device).min(limit),
            (Origin::CarriedForOthers, _) => (offer - carried).min(limit - device),
        }
    }

    fn expect(origin: Origin, resource: Resource, case: Case) -> Expect {
        let cpu = resource == Resource::Cpu;
        let refused = |kind| Expect::Refused(kind, Some(LimitOwner::SelfLimit));
        let sized = Expect::Sized { incomplete: false };
        match (origin, case) {
            (_, Case::Fits) => sized,
            (_, Case::DoesNotFitNow) if cpu => sized,
            (Origin::StewardsOwn, Case::DoesNotFitNow) => {
                Expect::Refused(RefusalKind::DoesNotFitNow, None)
            }
            (Origin::CarriedForOthers, Case::DoesNotFitNow) => refused(RefusalKind::DoesNotFitNow),
            (Origin::StewardsOwn, Case::NeverFits) => Expect::Refused(RefusalKind::NeverFits, None),
            (Origin::CarriedForOthers, Case::NeverFits) => refused(RefusalKind::NeverFits),
            (Origin::StewardsOwn, Case::LimitUnknown) => Expect::Unsized(Unsized::LimitUnknown),
            (Origin::CarriedForOthers, Case::LimitUnknown) => {
                refused(RefusalKind::Unknown(UnknownWhat::Limit))
            }
            (_, Case::UseUnknown | Case::CarriedUseUnknown) if cpu => sized,
            (Origin::StewardsOwn, Case::UseUnknown) => Expect::Unsized(Unsized::UseUnknown {
                limit: match resource {
                    Resource::Memory => MEM.0,
                    _ => PIDS.0,
                },
                owner: Owner::Governing(limit_ref(&governing(), resource)),
            }),
            (Origin::CarriedForOthers, Case::UseUnknown) => {
                Expect::Refused(RefusalKind::Unknown(UnknownWhat::Use), None)
            }
            (Origin::StewardsOwn, Case::CarriedUseUnknown) => sized,
            (Origin::CarriedForOthers, Case::CarriedUseUnknown) => {
                refused(RefusalKind::Unknown(UnknownWhat::CarriedUse))
            }
            (Origin::StewardsOwn, Case::Incomplete) => Expect::Sized { incomplete: true },
            (Origin::CarriedForOthers, Case::Incomplete) => {
                Expect::Refused(RefusalKind::Unknown(UnknownWhat::Incomplete), None)
            }
            (Origin::StewardsOwn, Case::NoShare | Case::ShareZero) => sized,
            (Origin::CarriedForOthers, Case::NoShare | Case::ShareZero) => {
                refused(RefusalKind::NothingOffered)
            }
        }
    }

    fn run(origin: Origin, resource: Resource, case: Case) -> Answer {
        let mut governing = governing();
        let mut in_use = in_use();
        let mut share = half();
        match case {
            Case::LimitUnknown => match resource {
                Resource::Memory => governing.memory = None,
                Resource::Cpu => governing.cpu_millis = None,
                Resource::Pids => governing.pids = None,
            },
            Case::UseUnknown => in_use.device = Usage::default(),
            Case::CarriedUseUnknown => in_use.carried = Usage::default(),
            Case::Incomplete => {
                governing.memory = governing.memory.map(|g| governed(g.value, g.knob, true));
                governing.cpu_millis = governing
                    .cpu_millis
                    .map(|g| governed(g.value, g.knob, true));
                governing.pids = governing.pids.map(|g| governed(g.value, g.knob, true));
            }
            Case::NoShare => share = None,
            Case::ShareZero => share = Some(Share::per_mille(0).unwrap()),
            Case::Fits | Case::DoesNotFitNow | Case::NeverFits => {}
        }
        let offer = crate::share::offer(&governing, share);
        let request = request(resource, amount(origin, resource, case));
        admit(&governing, &offer, &in_use, origin, &request)
    }

    fn observed(answer: &Answer, resource: Resource) -> Expect {
        match answer {
            Answer::Admitted(admitted) => match sizing(admitted, resource) {
                Sizing::Sized { incomplete, .. } => Expect::Sized { incomplete },
                Sizing::Unsized(why) => Expect::Unsized(why),
            },
            Answer::Refused(refusals) => {
                let refusal = refusals.first();
                assert_eq!(refusals.iter().count(), 1, "{refusals:?}");
                assert_eq!(refusal.resource, resource);
                Expect::Refused(refusal.kind, refusal.owner.limit_owner())
            }
        }
    }

    /// Origin × resource × case.
    #[test]
    fn the_table_of_origin_resource_and_case() {
        let cases = [
            Case::Fits,
            Case::DoesNotFitNow,
            Case::NeverFits,
            Case::LimitUnknown,
            Case::UseUnknown,
            Case::CarriedUseUnknown,
            Case::Incomplete,
            Case::NoShare,
            Case::ShareZero,
        ];
        for origin in [Origin::StewardsOwn, Origin::CarriedForOthers] {
            for resource in RESOURCES {
                for case in cases {
                    let answer = run(origin, resource, case);
                    assert_eq!(
                        observed(&answer, resource),
                        expect(origin, resource, case),
                        "{origin:?} {resource:?} {case:?}: {answer:?}"
                    );
                    if let Answer::Admitted(admitted) = &answer {
                        assert_eq!(admitted.origin, origin);
                        for other in RESOURCES.into_iter().filter(|r| *r != resource) {
                            assert_eq!(
                                sizing(admitted, other),
                                Sizing::Unsized(Unsized::NotRequested)
                            );
                        }
                    }
                }
            }
        }
    }

    /// What carried work relies on, over a spread of shares, limits and completeness: with a
    /// non-zero share an offer exists exactly when the governing limit does, it is never larger,
    /// and it is incomplete exactly when the limit is. `carried` checks the offer and lets the
    /// governing limit's own refusals go, so this is what keeps those refusals unreachable.
    #[test]
    fn a_non_zero_share_offers_exactly_where_a_limit_governs_and_never_more() {
        let shares = [1u16, 2, 333, 499, 500, 501, 999, 1000];
        let values = [
            0u64,
            1,
            2,
            3,
            7,
            999,
            1_000,
            1_001,
            u64::from(u32::MAX),
            u64::MAX,
        ];
        for per_mille in shares {
            let share = Some(Share::per_mille(per_mille).unwrap());
            for value in values {
                for limit_state in [None, Some(false), Some(true)] {
                    let narrow = u32::try_from(value).unwrap_or(u32::MAX);
                    let governing = Governing {
                        memory: limit_state.map(|inc| governed(value, Knob::MemoryMax, inc)),
                        cpu_millis: limit_state.map(|inc| governed(narrow, Knob::CpuMax, inc)),
                        pids: limit_state.map(|inc| governed(narrow, Knob::PidsMax, inc)),
                    };
                    let offer = crate::share::offer(&governing, share);
                    for resource in RESOURCES {
                        let limit = super::governed(&governing, resource);
                        let offered = offered(&offer, resource);
                        assert_eq!(
                            offered.is_some(),
                            limit.is_some(),
                            "{per_mille} {value} {limit_state:?} {resource:?}"
                        );
                        if let (Some(offered), Some((limit, of, incomplete))) = (offered, limit) {
                            assert!(offered.value <= limit, "{per_mille} {value} {resource:?}");
                            assert_eq!(offered.incomplete, incomplete);
                            assert_eq!(offered.of, Some(of));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn processor_load_never_refuses_and_over_the_limit_always_does() {
        // Every other resource saturated: processor time is still measured against its limit.
        let mut in_use = in_use();
        in_use.device = Usage {
            memory_bytes: Some(MEM.0),
            pids: Some(PIDS.0 as u32),
        };
        let governing = governing();
        let offer = crate::share::offer(&governing, half());
        let at_limit = Request {
            cpu_millis: Some(CPU as u32),
            ..Request::default()
        };
        let Answer::Admitted(admitted) =
            admit(&governing, &offer, &in_use, Origin::StewardsOwn, &at_limit)
        else {
            panic!("the limit itself fits");
        };
        assert_eq!(
            admitted.cpu,
            Sizing::Sized {
                limit: CPU,
                owner: Owner::Governing(limit_ref(&governing, Resource::Cpu)),
                in_use: None,
                incomplete: false,
            }
        );
        let over = Request {
            cpu_millis: Some(CPU as u32 + 1),
            ..Request::default()
        };
        let Answer::Refused(refused) =
            admit(&governing, &offer, &in_use, Origin::StewardsOwn, &over)
        else {
            panic!("over the limit never fits");
        };
        assert_eq!(refused.first().kind, RefusalKind::NeverFits);
        assert_eq!(refused.first().limit, Some(CPU));
        assert_eq!(refused.first().in_use, None);
    }

    /// An offer that breaks the share invariants (larger than its limit, incomplete where the limit
    /// is not, or present with no limit) is refused as an unknown limit by what a release build
    /// runs, never admitted: the debug assertions are not the only guard.
    #[test]
    fn an_offer_that_breaks_its_invariants_is_refused_in_a_release_build() {
        let governing = governing();
        let of = limit_ref(&governing, Resource::Memory);
        let offer_of = |value, incomplete| Offer {
            share: half(),
            memory_bytes: Some(Offered {
                value,
                incomplete,
                of: Some(of),
            }),
            cpu_millis: None,
            pids: None,
        };
        let ask = request(Resource::Memory, 300);
        // Larger than its limit, and incomplete where the limit is complete: both would admit
        // 300 bytes in a release build that only asserted.
        for offer in [offer_of(MEM.0 * 2, false), offer_of(MEM.0 / 2, true)] {
            let refusal =
                carried_checked(&governing, &offer, &in_use(), &ask, Resource::Memory).unwrap_err();
            assert_eq!(refusal.kind, RefusalKind::Unknown(UnknownWhat::Limit));
            assert_eq!(refusal.owner, Owner::Governing(of), "{refusal:?}");
            assert_eq!(refusal.limit, Some(MEM.0));
            assert_eq!(refusal.requested, Some(300));
        }
        // An offer with no governing limit at all.
        let ungoverned = Governing {
            memory: None,
            ..governing
        };
        let refusal = carried_checked(
            &ungoverned,
            &offer_of(500, false),
            &in_use(),
            &ask,
            Resource::Memory,
        )
        .unwrap_err();
        assert_eq!(refusal.kind, RefusalKind::Unknown(UnknownWhat::Limit));
        assert_eq!(refusal.limit, None);
    }

    #[test]
    fn carried_work_within_the_offer_still_needs_the_device_headroom() {
        let governing = governing();
        let offer = crate::share::offer(&governing, half());
        let mut in_use = in_use();
        in_use.device.memory_bytes = Some(900);
        in_use.carried.memory_bytes = Some(0);
        let request = request(Resource::Memory, 300);
        let Answer::Refused(refused) = admit(
            &governing,
            &offer,
            &in_use,
            Origin::CarriedForOthers,
            &request,
        ) else {
            panic!("300 fits the offer of 500 but not the 100 free under the limit");
        };
        assert_eq!(
            *refused.first(),
            Refusal {
                resource: Resource::Memory,
                kind: RefusalKind::DoesNotFitNow,
                owner: Owner::Governing(limit_ref(&governing, Resource::Memory)),
                limit: Some(MEM.0),
                in_use: Some(900),
                requested: Some(300),
            }
        );
    }

    #[test]
    fn large_values_never_overflow() {
        let governing = Governing {
            memory: Some(governed(u64::MAX, Knob::MemoryMax, false)),
            cpu_millis: Some(governed(u32::MAX, Knob::CpuMax, false)),
            pids: Some(governed(u32::MAX, Knob::PidsMax, false)),
        };
        let whole = Some(Share::per_mille(1000).unwrap());
        let offer = crate::share::offer(&governing, whole);
        let everything = Request {
            memory_bytes: Some(u64::MAX),
            cpu_millis: Some(u32::MAX),
            pids: Some(u32::MAX),
        };
        let nothing_used = InUse {
            device: Usage {
                memory_bytes: Some(0),
                pids: Some(0),
            },
            carried: Usage {
                memory_bytes: Some(0),
                pids: Some(0),
            },
        };
        for origin in [Origin::StewardsOwn, Origin::CarriedForOthers] {
            assert!(matches!(
                admit(&governing, &offer, &nothing_used, origin, &everything),
                Answer::Admitted(_)
            ));
        }
        // Use above the limit (a racing reading) is nothing free, never a wrap.
        let over_used = InUse {
            device: Usage {
                memory_bytes: Some(u64::MAX),
                pids: Some(u32::MAX),
            },
            ..nothing_used
        };
        let Answer::Refused(refused) = admit(
            &governing,
            &offer,
            &over_used,
            Origin::StewardsOwn,
            &Request {
                memory_bytes: Some(1),
                cpu_millis: None,
                pids: Some(1),
            },
        ) else {
            panic!("nothing is free");
        };
        assert_eq!(refused.iter().count(), 2);
        assert!(refused
            .iter()
            .all(|refusal| refusal.kind == RefusalKind::DoesNotFitNow));
        let small = Governing {
            memory: Some(governed(10, Knob::MemoryMax, false)),
            ..governing
        };
        let Answer::Refused(refused) = admit(
            &small,
            &crate::share::offer(&small, whole),
            &InUse {
                device: Usage {
                    memory_bytes: Some(u64::MAX),
                    pids: Some(0),
                },
                ..nothing_used
            },
            Origin::StewardsOwn,
            &request(Resource::Memory, 5),
        ) else {
            panic!("use above a small limit leaves nothing free");
        };
        assert_eq!(refused.first().kind, RefusalKind::DoesNotFitNow);
    }

    /// Each refusal kind carries the owner whose limit refused it, with the values a person needs.
    #[test]
    fn every_refusal_kind_carries_its_owner() {
        let governing = governing();
        let memory = limit_ref(&governing, Resource::Memory);
        let offer = crate::share::offer(&governing, half());
        let in_use = in_use();
        let refusal = |origin, offer: &Offer, in_use: &InUse, request: &Request| match admit(
            &governing, offer, in_use, origin, request,
        ) {
            Answer::Refused(refused) => *refused.first(),
            Answer::Admitted(admitted) => panic!("admitted {admitted:?}"),
        };

        let never = refusal(
            Origin::StewardsOwn,
            &offer,
            &in_use,
            &request(Resource::Memory, 1_001),
        );
        assert_eq!(never.owner, Owner::Governing(memory));
        assert_eq!(
            (never.limit, never.in_use, never.requested),
            (Some(1_000), Some(600), Some(1_001))
        );

        let now = refusal(
            Origin::StewardsOwn,
            &offer,
            &in_use,
            &request(Resource::Memory, 401),
        );
        assert_eq!(now.kind, RefusalKind::DoesNotFitNow);
        assert_eq!(now.owner, Owner::Governing(memory));

        let share_owner = Owner::Share {
            share: half(),
            of: Some(memory),
        };
        let never = refusal(
            Origin::CarriedForOthers,
            &offer,
            &in_use,
            &request(Resource::Memory, 501),
        );
        assert_eq!(never.owner, share_owner);
        assert_eq!(
            (never.limit, never.in_use, never.requested),
            (Some(500), Some(100), Some(501))
        );

        let nothing = crate::share::offer(&governing, None);
        let none = refusal(
            Origin::CarriedForOthers,
            &nothing,
            &in_use,
            &request(Resource::Memory, 1),
        );
        assert_eq!(none.kind, RefusalKind::NothingOffered);
        assert_eq!(
            none.owner,
            Owner::Share {
                share: None,
                of: Some(memory)
            }
        );
        assert_eq!(none.owner.limit_owner(), Some(LimitOwner::SelfLimit));
        assert_eq!(none.limit, Some(0));
        let zero_share = Some(Share::per_mille(0).unwrap());
        let zero = crate::share::offer(&governing, zero_share);
        let zero = refusal(
            Origin::CarriedForOthers,
            &zero,
            &in_use,
            &request(Resource::Memory, 1),
        );
        assert_eq!(zero.kind, RefusalKind::NothingOffered);
        assert_eq!(
            zero.owner,
            Owner::Share {
                share: zero_share,
                of: Some(memory)
            }
        );

        let mut unknown_use = in_use;
        unknown_use.device = Usage::default();
        let unknown = refusal(
            Origin::CarriedForOthers,
            &offer,
            &unknown_use,
            &request(Resource::Memory, 1),
        );
        assert_eq!(unknown.kind, RefusalKind::Unknown(UnknownWhat::Use));
        assert_eq!(unknown.owner, Owner::Governing(memory));
        assert_eq!(
            unknown.owner.limit_owner(),
            None,
            "a service manager's: not asserted"
        );
        assert_eq!(unknown.in_use, None);
    }

    /// Whose limit, enforcer by enforcer. A limit the machine itself enforces is the device's own
    /// size, and a service manager's could have been set by the steward: neither is an operator's
    /// veto. Only a cluster agent or a container runtime is someone else running the level.
    #[test]
    fn physics_is_nobodys_veto_and_only_a_cluster_or_container_is_an_operator() {
        // Exhaustive by construction: a new enforcer fails to compile here until it is decided.
        fn expected(enforcer: Enforcer) -> Option<LimitOwner> {
            match enforcer {
                Enforcer::Machine
                | Enforcer::ServiceManager
                | Enforcer::Envelope
                | Enforcer::Unknown => None,
                Enforcer::ClusterAgent | Enforcer::ContainerRuntime => Some(LimitOwner::Operator),
            }
        }
        let every = [
            Enforcer::Machine,
            Enforcer::ClusterAgent,
            Enforcer::ServiceManager,
            Enforcer::ContainerRuntime,
            Enforcer::Envelope,
            Enforcer::Unknown,
        ];
        for enforcer in every {
            let of = LimitRef {
                enforcer,
                knob: Knob::MemoryMax,
                at: Level::Boundary(0),
            };
            assert_eq!(
                Owner::Governing(of).limit_owner(),
                expected(enforcer),
                "{enforcer:?}"
            );
            assert_eq!(
                Owner::Share {
                    share: half(),
                    of: Some(of)
                }
                .limit_owner(),
                Some(LimitOwner::SelfLimit),
                "the declared share is the steward's own line, whatever it is a share of"
            );
        }
        assert_eq!(
            Owner::Share {
                share: None,
                of: None
            }
            .limit_owner(),
            Some(LimitOwner::SelfLimit)
        );
        // The machine's own memory on a person's own device, refusing their own run.
        let machine = Governing {
            memory: Some(Governed {
                enforcer: Enforcer::Machine,
                knob: Knob::MemTotal,
                at: Level::Machine,
                ..governed(MEM.0, Knob::MemTotal, false)
            }),
            ..governing()
        };
        let Answer::Refused(refused) = admit(
            &machine,
            &crate::share::offer(&machine, None),
            &in_use(),
            Origin::StewardsOwn,
            &request(Resource::Memory, MEM.0 + 1),
        ) else {
            panic!("more than the machine has never fits");
        };
        assert_eq!(refused.first().kind, RefusalKind::NeverFits);
        assert_eq!(refused.first().owner.limit_owner(), None);
    }

    /// Own work is the permissive side, so it is never reached by omission: `Origin` has no
    /// `Default` and no conversion from a flag, and each variant names whose run it is.
    #[test]
    fn origin_is_said_by_the_caller_never_defaulted_or_read_from_a_flag() {
        use std::marker::PhantomData;
        // An inherent constant shadows the blanket trait's only where the bound holds.
        trait Lacks {
            const DEFAULT: bool = false;
            const FROM_BOOL: bool = false;
        }
        struct Probe<T>(PhantomData<T>);
        impl<T> Lacks for Probe<T> {}
        impl<T: Default> Probe<T> {
            const DEFAULT: bool = true;
        }
        impl<T: From<bool>> Probe<T> {
            const FROM_BOOL: bool = true;
        }
        // Checked at compile time: a constant assertion in a const item fails the build.
        const _: () = {
            assert!(
                !<Probe<Origin>>::DEFAULT,
                "Origin must not implement Default"
            );
            assert!(
                !<Probe<Origin>>::FROM_BOOL,
                "Origin must not convert from a flag"
            );
            // The probe itself sees types that do have them.
            assert!(<Probe<Request>>::DEFAULT);
            assert!(<Probe<bool>>::FROM_BOOL);
        };
        let own = Origin::StewardsOwn;
        let carried = Origin::CarriedForOthers;
        assert_ne!(own, carried);
    }

    #[test]
    fn a_run_that_declares_nothing_is_own_work_unsized_and_never_carried() {
        let governing = governing();
        let in_use = in_use();
        let offer = crate::share::offer(&governing, half());
        let empty = Request::default();
        assert!(empty.is_empty());
        assert_eq!(
            admit(&governing, &offer, &in_use, Origin::StewardsOwn, &empty),
            Answer::Admitted(Admitted {
                origin: Origin::StewardsOwn,
                memory: Sizing::Unsized(Unsized::NotRequested),
                cpu: Sizing::Unsized(Unsized::NotRequested),
                pids: Sizing::Unsized(Unsized::NotRequested),
            })
        );
        let Answer::Refused(refused) = admit(
            &governing,
            &offer,
            &in_use,
            Origin::CarriedForOthers,
            &empty,
        ) else {
            panic!("carried work must say what it needs");
        };
        assert_eq!(refused.iter().count(), 3);
        assert!(
            refused
                .iter()
                .all(|r| r.kind == RefusalKind::Unknown(UnknownWhat::Request)
                    && r.requested.is_none())
        );
        // With nothing offered, nothing offered is the answer, not the missing request.
        let nothing = crate::share::offer(&governing, None);
        let Answer::Refused(refused) = admit(
            &governing,
            &nothing,
            &in_use,
            Origin::CarriedForOthers,
            &empty,
        ) else {
            panic!("nothing is offered");
        };
        assert!(refused
            .iter()
            .all(|r| r.kind == RefusalKind::NothingOffered));
    }

    #[test]
    fn every_refused_resource_is_named_in_resource_order() {
        let governing = governing();
        let offer = crate::share::offer(&governing, half());
        let request = Request {
            memory_bytes: Some(1_001),
            cpu_millis: Some(1),
            pids: Some(61),
        };
        let Answer::Refused(refused) =
            admit(&governing, &offer, &in_use(), Origin::StewardsOwn, &request)
        else {
            panic!("two resources are refused");
        };
        let kinds: Vec<_> = refused.iter().map(|r| (r.resource, r.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                (Resource::Memory, RefusalKind::NeverFits),
                (Resource::Pids, RefusalKind::DoesNotFitNow),
            ]
        );
    }

    #[test]
    fn a_quota_becomes_a_request_without_its_disk() {
        let quota = ResourceQuota {
            memory_bytes: Some(1),
            cpu_millis: Some(2),
            pids: Some(3),
            disk_bytes: Some(4),
        };
        assert_eq!(
            Request::from_quota(&quota),
            Request {
                memory_bytes: Some(1),
                cpu_millis: Some(2),
                pids: Some(3),
            }
        );
    }

    #[test]
    fn use_is_read_from_meminfo_and_current_files_or_is_unknown() {
        assert_eq!(
            machine_memory_in_use("MemTotal: 2048 kB\nMemFree: 1 kB\nMemAvailable: 512 kB\n"),
            Some(1536 * 1024)
        );
        // No MemAvailable (very old kernels) is unknown, never MemTotal - MemFree.
        assert_eq!(
            machine_memory_in_use("MemTotal: 2048 kB\nMemFree: 1024 kB\n"),
            None
        );
        assert_eq!(machine_memory_in_use("MemAvailable: 512 kB\n"), None);
        assert_eq!(
            machine_memory_in_use("MemTotal: 512 kB\nMemAvailable: 2048 kB\n"),
            None
        );
        assert_eq!(machine_memory_in_use("garbage"), None);
        assert_eq!(
            machine_memory_in_use(&format!("MemTotal: {} kB\nMemAvailable: 0 kB\n", u64::MAX)),
            None,
            "a total that overflows bytes is unknown"
        );
        assert_eq!(parse_current("123456\n"), Some(123_456));
        assert_eq!(parse_current(" 7 "), Some(7));
        assert_eq!(parse_current("max\n"), None);
        assert_eq!(parse_current(""), None);
    }

    #[test]
    fn cgroup_memory_in_use_is_current_less_inactive_file_or_unknown() {
        let stat = "anon 100\nfile 900\nactive_file 300\ninactive_file 600\n";
        assert_eq!(cgroup_memory_in_use("1000\n", stat), Some(400));
        // A torn reading, where the cache outgrew the charge between the two reads, is unknown:
        // never zero in use, and never a wrap.
        assert_eq!(cgroup_memory_in_use("100\n", "inactive_file 600\n"), None);
        // Equal is a whole reading: nothing in the working set.
        assert_eq!(
            cgroup_memory_in_use("600\n", "inactive_file 600\n"),
            Some(0)
        );
        // No inactive_file line, an unparsable one, or an unparsable current: unknown.
        assert_eq!(cgroup_memory_in_use("1000\n", "anon 100\nfile 900\n"), None);
        assert_eq!(cgroup_memory_in_use("1000\n", "inactive_file many\n"), None);
        assert_eq!(cgroup_memory_in_use("1000\n", ""), None);
        assert_eq!(cgroup_memory_in_use("max\n", stat), None);
        // A key that merely starts with the name is not it.
        assert_eq!(
            cgroup_memory_in_use("1000\n", "inactive_file_x 600\n"),
            None
        );
    }

    /// The pieces a caller needs beside the answer are reachable without reaching into fields.
    #[test]
    fn offered_values_are_what_carried_work_is_measured_against() {
        let governing = governing();
        let offer = crate::share::offer(&governing, half());
        let memory: Option<Offered<u64>> = offer.memory_bytes;
        assert_eq!(memory.map(|m| m.value), Some(500));
        let _: Option<Governed<u64>> = governing.memory;
    }
}
