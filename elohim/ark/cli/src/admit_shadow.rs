//! `GATE_ADMIT=shadow`: the admission answer `ark task run` would give the Task it is about to
//! run, printed as one line on stderr. It decides nothing: no exit code, status line, record or
//! reuse decision reads it, and the Task runs exactly as it would with `GATE_ADMIT=off`.
//!
//! **Origin.** Every Task that reaches this point was accepted by [`crate::task::carried_here`],
//! which refuses any grant but [`placement_core::GrantScope::OwnEnvelope`]: the run is the
//! device's own steward's work by its provenance. That, and never this module's caller or an
//! environment variable, is what entitles the question to be asked as
//! [`Origin::StewardsOwn`] (`ark_core::admission`'s precondition). Own work is judged against the
//! governing limit, so the offer is undeclared: a share is what carried work is measured against.
//!
//! **Sensing.** The limit chain and what is in use are read through the one reader,
//! `elohim_device_runtime::limits` (`sense_with` and `sense_use_with`). That is the same reading
//! the supervisor's fingerprint carries as `Fingerprint::limits`, but the fingerprint also reads
//! the host name and kernel and carries no use, so the reader is called directly rather than
//! through the driver. The filesystem root is a fixture only when `EPR_UNDER_TEST=1` and
//! `EPR_HOST_ROOT` names one, the rule `epr device admit` follows.
//!
//! **Request.** A Task's request is its envelope's `requests` (`RuntimeEnvelope::requests`, the
//! declared request beside the `bound`). A spec without an envelope, or an envelope without
//! requests, requests nothing, and the answer says it was admitted unsized because nothing was
//! requested. No field is added to the spec: its CID and derivation key are untouched.
//!
//! **Setting.** `off` and unset do nothing: no read, no line. `shadow` reads and prints. Any
//! other value, `on` included, prints one line saying there is no such setting yet and is read as
//! `off`.
//!
//! The line names limits by kernel file, enforcer and level kind, in the words
//! [`ark_core::admission_words`] shares with `epr device admit`; it names no path, process or host.

use std::{
    ffi::{OsStr, OsString},
    io::Write,
    panic::{self, AssertUnwindSafe},
    path::Path,
};

use ark_core::{
    admission::{admit, Answer, InUse, Origin, Owner, Request, Sizing, Unsized, Usage},
    admission_words as words,
    limits::{LimitChain, Resource},
    manifest::RuntimeEnvelope,
    share::LimitRef,
};

/// The environment variable that turns the shadow on.
pub(crate) const GATE_ADMIT: &str = "GATE_ADMIT";

/// Every line this module prints begins with this, the unknown-setting note included, so none is
/// read as the gate's own `GATE_CARRY_ADMIT` line (`gate-grant.mjs`).
pub(crate) const PREFIX: &str = "ark task: admission (shadow): ";

/// Read only when `EPR_UNDER_TEST=1`: `1` makes the limit reader panic, for the test that shows
/// a reader failure is said in one line and nothing else.
const READER_PANICS_UNDER_TEST: &str = "ARK_ADMIT_READER_PANICS";

/// What `GATE_ADMIT` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setting {
    /// Read and print the answer; decide nothing.
    Shadow,
    /// Do nothing.
    Off,
}

/// The setting, and the line to print when the value is no setting at all.
pub(crate) fn setting(value: Option<&OsStr>) -> (Setting, Option<String>) {
    let Some(value) = value else {
        return (Setting::Off, None);
    };
    match value.to_str() {
        Some("off") => (Setting::Off, None),
        Some("shadow") => (Setting::Shadow, None),
        _ => {
            // The value is echoed shortened and printable, never as a second line.
            let shown: String = value
                .to_string_lossy()
                .chars()
                .filter(|c| !c.is_control())
                .take(32)
                .collect();
            (
                Setting::Off,
                Some(format!(
                    "{PREFIX}{GATE_ADMIT}={shown} is no such setting yet (shadow or off); read as off"
                )),
            )
        }
    }
}

/// The request a Task's envelope declares; none when it declares nothing.
pub(crate) fn request(envelope: Option<&RuntimeEnvelope>) -> Request {
    envelope
        .and_then(|envelope| envelope.requests.as_ref())
        .map(Request::from_quota)
        .unwrap_or_default()
}

/// The one shadow line for `request`, asked as the device's own work against `chain` and what is
/// in use under it.
pub(crate) fn line(chain: &LimitChain, device: Usage, request: &Request) -> String {
    let offer = ark_core::share::offer(&chain.governing, None);
    let in_use = InUse {
        device,
        // Own work is never measured against carried use; unknown, never zero.
        carried: Usage::default(),
    };
    let answer = admit(
        &chain.governing,
        &offer,
        &in_use,
        Origin::StewardsOwn,
        request,
    );
    format!(
        "{PREFIX}own work {}; governing memory limit {}; this decided nothing",
        verdict(chain, &answer),
        memory(chain, device)
    )
}

fn verdict(chain: &LimitChain, answer: &Answer) -> String {
    match answer {
        Answer::Admitted(admitted) => {
            let sizings = [
                (Resource::Memory, admitted.memory),
                (Resource::Cpu, admitted.cpu),
                (Resource::Pids, admitted.pids),
            ];
            if sizings
                .iter()
                .all(|(_, s)| *s == Sizing::Unsized(Unsized::NotRequested))
            {
                return "would be admitted unsized: the run requests no memory, cpu or tasks"
                    .to_owned();
            }
            let unsized_figure = sizings.iter().any(|(_, s)| {
                matches!(
                    s,
                    Sizing::Unsized(Unsized::LimitUnknown | Unsized::UseUnknown { .. })
                )
            });
            let parts: Vec<String> = sizings
                .iter()
                .map(|(resource, sizing)| {
                    let name = words::resource(*resource);
                    match sizing {
                        Sizing::Sized { .. } => format!("{name} fits"),
                        Sizing::Unsized(Unsized::NotRequested) => format!("{name} not requested"),
                        Sizing::Unsized(Unsized::LimitUnknown) => {
                            format!("{name} unsized, its limit unknown")
                        }
                        Sizing::Unsized(Unsized::UseUnknown { .. }) => {
                            format!("{name} unsized, what is in use unknown")
                        }
                    }
                })
                .collect();
            format!(
                "would be admitted {} ({})",
                if unsized_figure { "unsized" } else { "sized" },
                parts.join(", ")
            )
        }
        Answer::Refused(refusals) => {
            let parts: Vec<String> = refusals
                .iter()
                .map(|refusal| {
                    let resource = refusal.resource;
                    format!(
                        "{} {} (requested {}; limit {}, {})",
                        words::resource(resource),
                        words::refusal_kind(refusal.kind),
                        refusal
                            .requested
                            .map_or("nothing".to_owned(), |v| words::amount(resource, v)),
                        refusal
                            .limit
                            .map_or("unknown".to_owned(), |v| words::amount(resource, v)),
                        words::owner(chain, &refusal.owner)
                    )
                })
                .collect();
            format!("would be refused: {}", parts.join("; "))
        }
    }
}

fn memory(chain: &LimitChain, device: Usage) -> String {
    let Some(governed) = chain.governing.memory else {
        return "unknown".to_owned();
    };
    let of = LimitRef {
        enforcer: governed.enforcer,
        knob: governed.knob,
        at: governed.at,
    };
    format!(
        "{} ({}{}), {}",
        words::amount(Resource::Memory, governed.value),
        words::limit(chain, &of),
        if governed.incomplete {
            "; a tighter limit may exist unseen"
        } else {
            ""
        },
        words::in_use(Resource::Memory, &Owner::Governing(of), device.memory_bytes)
    )
}

/// Reads `GATE_ADMIT` and, under `shadow`, senses this device and prints the line for the Task
/// whose envelope is `envelope`. Writes only to stderr, best-effort; returns nothing a caller
/// could act on.
pub(crate) fn report(envelope: Option<&RuntimeEnvelope>) {
    let stderr = std::io::stderr();
    report_to(
        envelope,
        std::env::var_os(GATE_ADMIT).as_deref(),
        sensed,
        &mut stderr.lock(),
    );
}

/// [`report`] with its inputs handed in: the declared setting, how this device is sensed, and
/// where the lines go. Every line goes through [`say`], so a writer that fails changes nothing.
fn report_to(
    envelope: Option<&RuntimeEnvelope>,
    declared: Option<&OsStr>,
    sense: impl FnOnce() -> Result<(LimitChain, Usage), &'static str>,
    out: &mut dyn Write,
) {
    let (setting, note) = setting(declared);
    if let Some(note) = note {
        say(out, &note);
    }
    if setting == Setting::Off {
        return;
    }
    let request = request(envelope);
    match sense() {
        Ok((chain, device)) => say(out, &line(&chain, device, &request)),
        Err(why) => say(out, &format!("{PREFIX}not read: {why}")),
    }
}

/// Writes one line, best-effort: a closed or broken stderr loses the line and nothing else
/// (`eprintln!` would panic and end the Task before its result). Rust ignores SIGPIPE, so a
/// broken pipe arrives here as an error, which is dropped.
fn say(out: &mut dyn Write, line: &str) {
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// The panic hook in place before [`SilentPanics::install`].
type Hook = Box<dyn Fn(&panic::PanicHookInfo<'_>) + Sync + Send + 'static>;

/// While held, a panic prints nothing; dropping it puts back the hook that was in place, on every
/// path out of the sensing call (it is dropped after `catch_unwind` returns, never mid-unwind).
struct SilentPanics(Option<Hook>);

impl SilentPanics {
    fn install() -> Self {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(|_| {}));
        Self(Some(previous))
    }
}

impl Drop for SilentPanics {
    fn drop(&mut self) {
        if let Some(previous) = self.0.take() {
            panic::set_hook(previous);
        }
    }
}

/// The limit chain and what is in use, or why they could not be read.
fn sensed() -> Result<(LimitChain, Usage), &'static str> {
    let under_test = std::env::var_os("EPR_UNDER_TEST").as_deref() == Some(OsStr::new("1"));
    let fixture: Option<OsString> = under_test
        .then(|| std::env::var_os("EPR_HOST_ROOT"))
        .flatten();
    // Under test only: make the reader panic, so a test can see what a panic in it prints.
    let reader_panics = under_test
        && std::env::var_os(READER_PANICS_UNDER_TEST).as_deref() == Some(OsStr::new("1"));
    let read = || {
        assert!(
            !reader_panics,
            "{READER_PANICS_UNDER_TEST} asked the reader to fail"
        );
        let parallelism = match &fixture {
            Some(_) => None,
            None => std::thread::available_parallelism()
                .ok()
                .and_then(|count| u32::try_from(count.get()).ok()),
        };
        let probe = elohim_device_runtime::limits::Probe {
            root: Path::new(fixture.as_deref().unwrap_or(OsStr::new("/"))),
            // Under a fixture root the real environment's markers do not apply.
            env: &|name| match &fixture {
                Some(_) => None,
                None => std::env::var_os(name),
            },
            parallelism,
        };
        let chain = elohim_device_runtime::limits::sense_with(&probe);
        let device = elohim_device_runtime::limits::sense_use_with(&probe, &chain);
        (chain, device)
    };
    // The reader returns unknowns rather than failing; a panic in it must still change nothing,
    // and print nothing but the one not-read line. The hook is process-wide; it is swapped here
    // only because both callers (task.rs and task_native.rs) reach this point before they start
    // any thread, so no other panic can land in the window.
    let (chain, device) = {
        let _silent = SilentPanics::install();
        panic::catch_unwind(AssertUnwindSafe(read))
    }
    .map_err(|_| "the limit reader failed")?;
    if chain.hard.memory_bytes.is_none()
        && chain.hard.cores.is_none()
        && chain.boundaries.is_empty()
    {
        return Err("neither the machine's size nor any enclosing limit could be read");
    }
    Ok((chain, device))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_core::{
        limits::{
            Boundary, BoundaryKind, CgroupState, CoresSource, Enforcer, Governed, Governing, Hard,
            Knob, Level, Reading, Unseen,
        },
        manifest::ResourceQuota,
    };
    use std::path::PathBuf;

    /// A bare machine whose own 8 GiB governs memory; nothing else known.
    fn machine() -> LimitChain {
        LimitChain {
            hard: Hard {
                memory_bytes: Some(8 << 30),
                cores: Some(4),
                cores_source: CoresSource::CpuInfo,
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

    /// A service-manager scope's memory.max governs, its path a real-looking one.
    fn scope() -> LimitChain {
        let mut chain = machine();
        chain.boundaries.push(Boundary {
            kind: BoundaryKind::ServiceManagerScope,
            enforcer: Enforcer::ServiceManager,
            source: PathBuf::from("/sys/fs/cgroup/user.slice/session-7.scope"),
            writable: Some(false),
            memory_max: Reading::Limit(2 << 30),
            memory_high: Reading::NoLimit,
            cpu_quota_millis: Reading::NoLimit,
            cpuset_cpus: Reading::Unknown,
            pids_max: Reading::NoLimit,
        });
        chain.governing.memory = Some(Governed {
            value: 2 << 30,
            at: Level::Boundary(0),
            enforcer: Enforcer::ServiceManager,
            knob: Knob::MemoryMax,
            incomplete: true,
            unseen: Unseen::default(),
        });
        chain
    }

    fn used(bytes: u64) -> Usage {
        Usage {
            memory_bytes: Some(bytes),
            pids: None,
        }
    }

    fn memory(bytes: u64) -> Request {
        Request {
            memory_bytes: Some(bytes),
            ..Request::default()
        }
    }

    #[test]
    fn unset_and_off_do_nothing_shadow_reads_and_anything_else_is_said_and_read_as_off() {
        assert_eq!(setting(None), (Setting::Off, None));
        assert_eq!(setting(Some(OsStr::new("off"))), (Setting::Off, None));
        assert_eq!(setting(Some(OsStr::new("shadow"))), (Setting::Shadow, None));
        for other in ["on", "", "SHADOW", "enforce"] {
            let (got, note) = setting(Some(OsStr::new(other)));
            assert_eq!(got, Setting::Off, "{other}");
            let note = note.expect("an unknown value is said");
            assert!(note.contains("is no such setting yet"), "{note}");
            assert!(note.ends_with("read as off"), "{note}");
            assert!(note.starts_with(PREFIX), "{note}");
            assert!(!note.contains("admit"), "no bare admit: {note}");
        }
        let (_, note) = setting(Some(OsStr::new("on\nark task: admission (shadow): forged")));
        assert_eq!(note.unwrap().lines().count(), 1);
    }

    /// A stderr that is closed: every write and flush fails.
    struct Unwritable(usize);

    impl Write for Unwritable {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            self.0 += 1;
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }

    #[test]
    fn a_writer_that_always_fails_changes_nothing_and_every_line_is_still_offered() {
        let read = || Ok((machine(), used(4096)));
        let unread = || Err("neither the machine's size nor any enclosing limit could be read");
        for declared in [None, Some("off"), Some("shadow"), Some("on")] {
            let declared = declared.map(OsStr::new);
            // Each returns normally: no panic, nothing to act on.
            let mut closed = Unwritable(0);
            report_to(None, declared, read, &mut closed);
            let mut closed_unread = Unwritable(0);
            report_to(None, declared, unread, &mut closed_unread);
            // A writable stderr gets exactly the lines a closed one was offered.
            let mut open = Vec::new();
            report_to(None, declared, read, &mut open);
            let offered = String::from_utf8(open).expect("utf-8").lines().count();
            assert_eq!(closed.0 > 0, offered > 0, "{declared:?}");
        }
        let mut open = Vec::new();
        report_to(None, Some(OsStr::new("shadow")), read, &mut open);
        assert_eq!(
            String::from_utf8(open).expect("utf-8"),
            format!("{}\n", line(&machine(), used(4096), &request(None)))
        );
        let mut open = Vec::new();
        report_to(None, Some(OsStr::new("on")), unread, &mut open);
        assert_eq!(
            String::from_utf8(open).expect("utf-8"),
            format!(
                "{}\n",
                setting(Some(OsStr::new("on")))
                    .1
                    .expect("an unknown value is said")
            )
        );
        let mut open = Vec::new();
        report_to(None, Some(OsStr::new("shadow")), unread, &mut open);
        assert_eq!(
            String::from_utf8(open).expect("utf-8"),
            format!(
                "{PREFIX}not read: neither the machine's size nor any enclosing limit could be \
                 read\n"
            )
        );
    }

    #[test]
    fn a_task_that_requests_nothing_is_admitted_unsized_and_the_machine_governs() {
        let text = line(&machine(), used(4096), &request(None));
        assert_eq!(
            text,
            "ark task: admission (shadow): own work would be admitted unsized: the run requests no \
             memory, cpu or tasks; governing memory limit 8589934592 bytes (MemTotal: this device's own \
             size), in use (MemTotal less MemAvailable) 4096 bytes; this decided nothing"
        );
        // An envelope without requests requests nothing too; its bound is a limit, not a request.
        let envelope = RuntimeEnvelope {
            bound: ResourceQuota {
                memory_bytes: Some(1),
                ..ResourceQuota::default()
            },
            ..RuntimeEnvelope::default()
        };
        assert!(request(Some(&envelope)).is_empty());
    }

    #[test]
    fn a_declared_request_is_sized_or_refused_by_whose_limit() {
        let envelope = RuntimeEnvelope {
            requests: Some(ResourceQuota {
                memory_bytes: Some(1 << 30),
                ..ResourceQuota::default()
            }),
            ..RuntimeEnvelope::default()
        };
        let asked = request(Some(&envelope));
        assert_eq!(asked.memory_bytes, Some(1 << 30));
        let fits = line(&machine(), used(0), &asked);
        assert!(
            fits.contains(
                "own work would be admitted sized (memory fits, cpu not requested, tasks not \
                 requested)"
            ),
            "{fits}"
        );
        let never = line(&machine(), used(0), &memory(9 << 30));
        assert!(
            never.contains(
                "would be refused: memory never fits (requested 9663676416 bytes; limit \
                 8589934592 bytes, MemTotal: this device's own size)"
            ),
            "{never}"
        );
        let now = line(&machine(), used(8 << 30), &memory(1));
        assert!(now.contains("memory does not fit now"), "{now}");
        assert!(now.ends_with("this decided nothing"), "{now}");
    }

    #[test]
    fn an_unknown_figure_admits_own_work_unsized_and_says_which() {
        let unknown_use = line(&machine(), Usage::default(), &memory(1));
        assert!(
            unknown_use.contains(
                "would be admitted unsized (memory unsized, what is in use unknown, cpu not \
                 requested, tasks not requested)"
            ),
            "{unknown_use}"
        );
        assert!(
            unknown_use.contains("own size), in use unknown;"),
            "{unknown_use}"
        );
        let mut no_limit = machine();
        no_limit.governing.memory = None;
        let text = line(&no_limit, used(0), &memory(1));
        assert!(text.contains("memory unsized, its limit unknown"), "{text}");
        assert!(text.contains("governing memory limit unknown;"), "{text}");
    }

    #[test]
    fn a_cgroup_limit_names_its_enforcer_and_kind_never_its_path() {
        let text = line(&scope(), used(1024), &request(None));
        assert!(
            text.contains(
                "governing memory limit 2147483648 bytes (memory.max by service-manager at \
                 service-manager-scope; a tighter limit may exist unseen), in use (working set) \
                 1024 bytes"
            ),
            "{text}"
        );
        assert!(!text.contains('/'), "no path: {text}");
        assert!(!text.contains("session-7"), "{text}");
        assert_eq!(text.lines().count(), 1);
    }
}
