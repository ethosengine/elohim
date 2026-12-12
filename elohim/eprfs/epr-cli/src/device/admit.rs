//! `epr device admit`: ask, read-only, whether one run's request fits this device now.
//!
//! It is a question about a hypothetical run, never a decision: it starts and holds nothing, and
//! its `--carried` flag only chooses which origin the question is asked as. The output says which
//! ("asked as own work" / "asked as carried work"), so the flag is never mistaken for the
//! provenance a run that starts must carry (`ark_core::admission`'s precondition).
//!
//! It senses the limit chain and what is in use through the one reader
//! (`elohim_device_runtime::limits`), reads the device's declared offer, and prints
//! `ark_core::admission::admit`'s answer. It writes nothing and holds nothing for the run: a
//! request reserves nothing, so two runs told "fits" together can jointly exceed the limit.
//!
//! The default output names each level by its kind and enforcer, never by its cgroup path.
//! Memory in use is read by one of two different measures, and each is labelled as what it is:
//! at a cgroup level, "in use (working set)", `memory.current` less the inactive file cache; when
//! the machine governs, "in use (MemTotal less MemAvailable)", where `MemAvailable` is the
//! kernel's own estimate of what it could make available. Both leave some reclaimable cache out,
//! so a run the kernel would make room for is less often refused for cache it would drop, but they
//! are not the same measure and their figures are not comparable.
//!
//! What carried work already uses is passed as UNKNOWN, never as zero. Carried runs (a gate drawn
//! for a sibling) already run on this device today without being attributed to carried work, so
//! "zero in use by carried work" would be a claim nothing measured. Carried memory and pids
//! requests are therefore refused as unknown until that use is sensed; a carried processor
//! request, never measured against use, can be admitted.

use std::{path::Path, process::ExitCode};

use ark_core::{
    admission::{
        admit, Answer, InUse, Origin, Owner, Refusal, RefusalKind, Request, Sizing, UnknownWhat,
        Unsized, Usage,
    },
    limits::{Enforcer, Level, LimitChain, Resource},
    share::{LimitRef, Share},
};

use super::{capacity, limits_view};

/// What one call asks. The origin is the question's, not a run's: this verb starts nothing.
#[derive(Debug, PartialEq, Eq)]
struct Asking {
    origin: Origin,
    request: Request,
}

fn parse(args: &[String]) -> Result<Asking, String> {
    // A hypothetical run asked as the steward's own unless `--carried` says otherwise; the output
    // names which it was asked as.
    let mut asking = Asking {
        origin: Origin::StewardsOwn,
        request: Request::default(),
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |what: &str| -> Result<u64, String> {
            let text = iter.next().ok_or_else(|| format!("{arg} needs {what}"))?;
            text.parse::<u64>()
                .map_err(|_| format!("{arg} {text} is not a whole number of {what}"))
        };
        match arg.as_str() {
            "--carried" => asking.origin = Origin::CarriedForOthers,
            "--memory" => asking.request.memory_bytes = Some(value("bytes")?),
            "--cpu" => {
                asking.request.cpu_millis = Some(
                    u32::try_from(value("thousandths of a core")?)
                        .map_err(|_| "--cpu is too large".to_owned())?,
                )
            }
            "--pids" => {
                asking.request.pids = Some(
                    u32::try_from(value("tasks")?).map_err(|_| "--pids is too large".to_owned())?,
                )
            }
            other => {
                return Err(format!(
                    "unexpected admit argument {other}; admit takes [--carried] [--memory <bytes>] \
                     [--cpu <millis>] [--pids <tasks>]"
                ))
            }
        }
    }
    Ok(asking)
}

/// The declared share, and a note when the offer could not be read: an unresolved device layout
/// (no config directory to read it from) or an unreadable file. Either is read as nothing offered
/// and said, never silently.
fn declared_share(config_dir: Option<&Path>) -> (Option<Share>, Option<&'static str>) {
    let Some(config_dir) = config_dir else {
        return (
            None,
            Some(
                "offer: the device layout could not be resolved, so the offer could not be read; \
                 read as nothing offered (see epr device status)",
            ),
        );
    };
    match capacity::read_offer(config_dir) {
        // Validation already refused an out-of-range share.
        Ok(declared) => (
            declared
                .and_then(|declared| declared.share_per_mille)
                .and_then(|share| Share::try_from(share).ok()),
            None,
        ),
        Err(_) => (
            None,
            Some(
                "offer: device-offer.json is unreadable; read as nothing offered (see epr device \
                 status)",
            ),
        ),
    }
}

/// Answer the request on this device. Exit 0 when admitted, 1 when refused.
pub(super) fn run(args: &[String]) -> Result<ExitCode, String> {
    let asking = parse(args)?;
    let env = |name: &str| std::env::var(name).ok();
    let root = capacity::host_root(&env);
    let probe = elohim_device_runtime::limits::Probe {
        root: Path::new(root.as_deref().unwrap_or("/")),
        env: &|name| match &root {
            // Under a fixture root the real environment's markers do not apply.
            Some(_) => None,
            None => std::env::var_os(name),
        },
        parallelism: match &root {
            Some(_) => None,
            None => std::thread::available_parallelism()
                .ok()
                .and_then(|count| u32::try_from(count.get()).ok()),
        },
    };
    let chain = elohim_device_runtime::limits::sense_with(&probe);
    let device = elohim_device_runtime::limits::sense_use_with(&probe, &chain);

    let config_dir = elohim_device_runtime::layout::resolve()
        .ok()
        .and_then(|layout| layout.config_dir().ok().map(Path::to_owned));
    let (share, offer_note) = declared_share(config_dir.as_deref());
    let offer = ark_core::share::offer(&chain.governing, share);
    let in_use = InUse {
        device,
        // Unknown, never zero: see the module documentation.
        carried: Usage::default(),
    };
    let origin = asking.origin;
    let answer = admit(&chain.governing, &offer, &in_use, origin, &asking.request);
    for line in render(&chain, origin, &answer, offer_note) {
        println!("{line}");
    }
    Ok(match answer {
        Answer::Admitted(_) => ExitCode::SUCCESS,
        Answer::Refused(_) => ExitCode::from(1),
    })
}

fn render(
    chain: &LimitChain,
    origin: Origin,
    answer: &Answer,
    offer_note: Option<&str>,
) -> Vec<String> {
    // A question about a hypothetical run, never a decision: both forms say so.
    let asked = match origin {
        Origin::StewardsOwn => "asked as own work (a hypothetical run; this decides nothing)",
        Origin::CarriedForOthers => {
            "asked as carried work (a hypothetical run; this decides nothing)"
        }
    };
    let mut lines = Vec::new();
    match answer {
        Answer::Admitted(admitted) => {
            lines.push(format!("admit: {asked} — admitted"));
            for (resource, sizing) in [
                (Resource::Memory, admitted.memory),
                (Resource::Cpu, admitted.cpu),
                (Resource::Pids, admitted.pids),
            ] {
                lines.push(format!("  {}", sizing_line(chain, resource, &sizing)));
            }
        }
        Answer::Refused(refusals) => {
            lines.push(format!("admit: {asked} — refused"));
            for refusal in refusals.iter() {
                lines.push(format!("  {}", refusal_line(chain, refusal)));
            }
        }
    }
    if let Some(note) = offer_note {
        lines.push(format!("  {note}"));
    }
    lines.push(
        "  nothing is reserved: runs admitted together can jointly exceed the limit".to_owned(),
    );
    lines.push(format!("plain: {}", plain(answer, offer_note.is_some())));
    lines
}

fn resource_name(resource: Resource) -> &'static str {
    match resource {
        Resource::Memory => "memory",
        Resource::Cpu => "cpu",
        // Kernel tasks: processes and their threads, which is what `pids.max` counts.
        Resource::Pids => "tasks",
    }
}

fn amount(resource: Resource, value: u64) -> String {
    match resource {
        Resource::Memory => format!("{value} bytes"),
        Resource::Cpu => format!("{value} millis"),
        Resource::Pids => format!("{value} tasks"),
    }
}

fn level(chain: &LimitChain, at: Level) -> &'static str {
    match at {
        Level::Machine => "the machine",
        Level::Boundary(index) => chain
            .boundaries
            .get(index)
            .map_or("a boundary", |boundary| limits_view::kind(boundary.kind)),
    }
}

fn limit_words(chain: &LimitChain, of: &LimitRef) -> String {
    // The machine's own size is physics, nobody's rule (`Owner::limit_owner` is `None`): it is
    // named as the device's size, never "by" anyone.
    if of.enforcer == Enforcer::Machine {
        return format!("{}: this device's own size", limits_view::knob(of.knob));
    }
    format!(
        "{} by {} at {}",
        limits_view::knob(of.knob),
        limits_view::enforcer(of.enforcer),
        level(chain, of.at)
    )
}

fn owner_words(chain: &LimitChain, owner: &Owner) -> String {
    match owner {
        Owner::Governing(of) => limit_words(chain, of),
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
            limit_words(chain, of)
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

fn use_words(resource: Resource, owner: &Owner, in_use: Option<u64>) -> String {
    match (resource, owner, in_use) {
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

fn sizing_line(chain: &LimitChain, resource: Resource, sizing: &Sizing) -> String {
    let name = resource_name(resource);
    match sizing {
        Sizing::Sized {
            limit,
            owner,
            in_use,
            incomplete,
        } => format!(
            "{name}: fits — limit {} ({}); {}{}",
            amount(resource, *limit),
            owner_words(chain, owner),
            use_words(resource, owner, *in_use),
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
            owner_words(chain, owner)
        ),
    }
}

fn kind_words(kind: RefusalKind) -> &'static str {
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

fn refusal_line(chain: &LimitChain, refusal: &Refusal) -> String {
    let resource = refusal.resource;
    format!(
        "{}: {} — requested {}; limit {} ({}); {}",
        resource_name(resource),
        kind_words(refusal.kind),
        refusal
            .requested
            .map_or("nothing".to_owned(), |value| amount(resource, value)),
        refusal
            .limit
            .map_or("unknown".to_owned(), |value| amount(resource, value)),
        owner_words(chain, &refusal.owner),
        use_words(resource, &refusal.owner, refusal.in_use)
    )
}

/// One sentence for a person.
/// The answer in one plain sentence. `offer_unread` says the offer could not be read (an
/// unresolved layout or an unreadable file), which is not the same as no share declared.
fn plain(answer: &Answer, offer_unread: bool) -> String {
    let refusal = match answer {
        Answer::Admitted(_) => {
            return "This run fits now. Nothing is held for it, so another run started at the \
                    same moment could take the same room."
                .to_owned()
        }
        Answer::Refused(refusals) => refusals.first(),
    };
    let name = resource_name(refusal.resource);
    match (refusal.kind, refusal.owner) {
        (RefusalKind::NeverFits, Owner::Governing(of)) if of.enforcer == Enforcer::Machine => {
            format!(
                "This run asks for more {name} than this device has, so it will never fit here."
            )
        }
        (RefusalKind::NeverFits, Owner::Governing(_)) => format!(
            "This run asks for more {name} than this device's limit allows, so it will never fit \
             here."
        ),
        (RefusalKind::NeverFits, Owner::Share { .. }) => format!(
            "This run asks for more {name} than this device offers to work carried for others."
        ),
        (RefusalKind::DoesNotFitNow, _) => {
            format!("Not enough {name} is free right now; it may fit later.")
        }
        (RefusalKind::NothingOffered, Owner::Share { share: None, .. }) if offer_unread => {
            "This device offers nothing to work carried for others: its offer could not be read, \
             and was taken as nothing offered (see epr device status)."
                .to_owned()
        }
        (RefusalKind::NothingOffered, Owner::Share { share: None, .. }) => {
            "This device offers nothing to work carried for others: no share is declared \
             (epr device offer --share)."
                .to_owned()
        }
        (RefusalKind::NothingOffered, _) => {
            "This device offers nothing to work carried for others: its declared share is zero."
                .to_owned()
        }
        (RefusalKind::Unknown(what), _) => format!(
            "This device cannot tell {}, so it does not carry others' work on a guess.",
            match what {
                UnknownWhat::Limit => format!("its {name} limit"),
                UnknownWhat::Incomplete => format!("whether a tighter {name} limit is hidden"),
                UnknownWhat::Use => format!("how much {name} is in use"),
                UnknownWhat::CarriedUse => format!("how much {name} carried work already uses"),
                UnknownWhat::Request => "what the run needs".to_owned(),
            }
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_core::limits::{CgroupState, CoresSource, Governed, Governing, Hard, Knob, Unseen};

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    /// A bare machine whose own 8 GiB of memory governs, nothing in use.
    fn machine_chain() -> LimitChain {
        LimitChain {
            hard: Hard {
                memory_bytes: Some(8 << 30),
                cores: None,
                cores_source: CoresSource::Unknown,
                virtual_machine: Some(false),
            },
            boundaries: Vec::new(),
            cgroup: CgroupState::V1Only,
            governing: Governing {
                memory: Some(Governed {
                    value: 8 << 30,
                    at: Level::Machine,
                    enforcer: Enforcer::Machine,
                    knob: Knob::MemTotal,
                    incomplete: false,
                    unseen: Unseen::default(),
                }),
                cpu_millis: None,
                pids: None,
            },
        }
    }

    #[test]
    fn the_machines_own_memory_reads_as_the_devices_size_not_anyones_rule() {
        let chain = machine_chain();
        let request = Request {
            memory_bytes: Some(9 << 30),
            ..Request::default()
        };
        let in_use = InUse {
            device: Usage {
                memory_bytes: Some(0),
                pids: None,
            },
            carried: Usage::default(),
        };
        let offer = ark_core::share::offer(&chain.governing, None);
        let answer = admit(
            &chain.governing,
            &offer,
            &in_use,
            Origin::StewardsOwn,
            &request,
        );
        let text = render(&chain, Origin::StewardsOwn, &answer, None).join("\n");
        assert!(
            text.contains("limit 8589934592 bytes (MemTotal: this device's own size)"),
            "{text}"
        );
        assert!(!text.contains("by machine"), "{text}");
        assert!(
            text.contains(
                "plain: This run asks for more memory than this device has, so it will never fit \
                 here."
            ),
            "{text}"
        );
        assert!(!text.contains("limit allows"), "{text}");
    }

    /// The machine's figure and a cgroup's are different measures and are labelled apart.
    #[test]
    fn the_machines_memory_in_use_is_not_called_a_working_set() {
        let chain = machine_chain();
        let request = Request {
            memory_bytes: Some(1 << 20),
            ..Request::default()
        };
        let in_use = InUse {
            device: Usage {
                memory_bytes: Some(4096),
                pids: None,
            },
            carried: Usage::default(),
        };
        let offer = ark_core::share::offer(&chain.governing, None);
        let answer = admit(
            &chain.governing,
            &offer,
            &in_use,
            Origin::StewardsOwn,
            &request,
        );
        let text = render(&chain, Origin::StewardsOwn, &answer, None).join("\n");
        assert!(
            text.contains("in use (MemTotal less MemAvailable) 4096 bytes"),
            "{text}"
        );
        assert!(!text.contains("working set"), "{text}");
    }

    #[test]
    fn an_unread_offer_is_not_said_to_be_an_undeclared_share() {
        let chain = machine_chain();
        let request = Request {
            memory_bytes: Some(1 << 20),
            ..Request::default()
        };
        let in_use = InUse {
            device: Usage {
                memory_bytes: Some(0),
                pids: None,
            },
            carried: Usage::default(),
        };
        let offer = ark_core::share::offer(&chain.governing, None);
        let answer = admit(
            &chain.governing,
            &offer,
            &in_use,
            Origin::CarriedForOthers,
            &request,
        );
        let (_, note) = declared_share(None);
        let unread = render(&chain, Origin::CarriedForOthers, &answer, note).join("\n");
        assert!(
            unread.contains("plain: This device offers nothing"),
            "{unread}"
        );
        assert!(unread.contains("its offer could not be read"), "{unread}");
        assert!(!unread.contains("no share is declared"), "{unread}");
        let undeclared = render(&chain, Origin::CarriedForOthers, &answer, None).join("\n");
        assert!(undeclared.contains("no share is declared"), "{undeclared}");
    }

    #[test]
    fn an_offer_that_cannot_be_read_is_said_and_offers_nothing() {
        // No device layout: nothing to read the offer from, said as such.
        let (share, note) = declared_share(None);
        assert_eq!(share, None);
        let note = note.expect("an unresolved layout is said");
        assert!(
            note.contains("device layout could not be resolved"),
            "{note}"
        );
        assert!(note.contains("nothing offered"), "{note}");
        // An unreadable file is said too.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("device-offer.json"), "garbage").unwrap();
        let (share, note) = declared_share(Some(dir.path()));
        assert_eq!(share, None);
        assert!(note.unwrap().contains("unreadable"));
        // No file is no declaration, nothing to say beyond the answer itself.
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(declared_share(Some(empty.path())), (None, None));
        std::fs::write(
            empty.path().join("device-offer.json"),
            r#"{"version":1,"sharePerMille":250}"#,
        )
        .unwrap();
        assert_eq!(
            declared_share(Some(empty.path())),
            (Some(Share::per_mille(250).unwrap()), None)
        );
    }

    #[test]
    fn the_request_is_parsed_and_bad_numbers_are_refused() {
        assert_eq!(
            parse(&args(&[
                "--carried",
                "--memory",
                "5",
                "--cpu",
                "6",
                "--pids",
                "7"
            ])),
            Ok(Asking {
                origin: Origin::CarriedForOthers,
                request: Request {
                    memory_bytes: Some(5),
                    cpu_millis: Some(6),
                    pids: Some(7),
                },
            })
        );
        assert_eq!(
            parse(&args(&[])),
            Ok(Asking {
                origin: Origin::StewardsOwn,
                request: Request::default(),
            })
        );
        assert!(parse(&args(&["--memory"])).is_err());
        assert!(parse(&args(&["--memory", "1G"])).is_err());
        assert!(parse(&args(&["--cpu", "99999999999"])).is_err());
        assert!(parse(&args(&["--root", "/"])).is_err());
        // Kernel tasks, threads included: the flag keeps its name, the words say tasks.
        assert_eq!(
            parse(&args(&["--pids", "x"])),
            Err("--pids x is not a whole number of tasks".to_owned())
        );
        assert!(parse(&args(&["--bogus"]))
            .unwrap_err()
            .contains("[--pids <tasks>]"));
    }
}
