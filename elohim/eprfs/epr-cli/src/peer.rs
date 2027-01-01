//! `epr peer` — this device as one of its person's devices on the steward channel (spec
//! `2026-10-23-workspaces-cooperate-as-devices-design.md` §3.2–§3.3).
//!
//! - `id` prints the node id this device's peer answers on, minting the iroh key on first use, so
//!   `epr actor device endpoint --node-id` can name it on the roster.
//! - `serve` runs the device peer: the tier ALPN over this device's channel tree and the steward
//!   topic's gossip, both answering admitted devices only. Long-running; declared as an on-demand
//!   command, never started at workspace boot.
//! - `status` prints one line per admitted device: its last folded head, its age, and how many
//!   events were folded from it, read from the head table the daemon persists.
//! - `leases` prints the steward lease view (§3.4): for each steward-scoped resource a live lease
//!   names, whether this device's lease is effective, pending or unconfirmed, or another device
//!   holds it. It reads the flow store and the head table only, never the network, so it answers
//!   while `serve` runs; berth polls it to settle a steward-scoped claim.
//! - `verdicts` reads completed gate verdicts folded from admitted sibling devices. It is a pure
//!   local projection read; sibling evidence never becomes an independent witness or quorum vote.
//! - `artifacts` reads the `artifact-produce@1` custody records folded from admitted sibling
//!   devices for one derivation key (artifact-store design §3.b.1): who holds which output, under
//!   which manifest. `epr artifact fetch` resolves its holders through the same read.
//!
//! The iroh key lives at `$XDG_CONFIG_HOME/epr/peer/iroh.key` (mode 0600). Neither it nor the
//! device key is ever printed, logged or copied: the device key is reached only as a signer.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, SecondsFormat, Utc};
use elohim_device_runtime::layout::DeviceLayout;
use elohim_epr_rea::participants::{read_signers, SignerReading};
use elohim_epr_rea::{FlowEvent, FlowRecord, FlowStore, ParticipantRow};
use eprfs_peer::{
    lease_events, other_devices, peer_from_arg, rebuild_lease_events, relay_from_env,
    roster_rows_from_file, slots, Admission, CrossingAllowList, FoldCoverageState, HeadTable,
    LeaseRebuild, LeaseVerdict, NodeAddr, PeerConfig, PeerDaemon, PeerError, PeerKey, Rules,
    RulesState, StewardScope, WithheldCrossing, ARTIFACT_PRODUCE_KIND, ARTIFACT_PRODUCE_MEASURE,
    KIND_SLOT, MEASURE_SLOT,
};
use serde::Serialize;

use crate::actor::{
    channel_standing, steward_lineage, ActorError, ChannelStanding, StewardLineage,
};
use crate::device_key::{self, DeviceKey};
use crate::flow::carry::halt;
use crate::flow::carry::{live_carries, own_declines, sibling_declines, LiveCarry};
use crate::flow::intend::{
    own_state, parse_joined_closures, unix_slot_ms, INTENT_TAG, KINDS, LANDING_MEASURE,
};
use crate::flow::misses::{
    absent_integration_refs, landing_probe_with, offerable_misses, open_misses, OpenMiss,
    SettledBy, SettledMiss, INTEGRATION_REFS,
};
use crate::flow::via_device;

/// Where the crossing allow-list is read from, under the checkout.
pub const POLICY_REL: &str = "genesis/agentic/pool-policy.json";

/// The stdout prefix a supervisor waits for before treating `epr peer serve` as ready.
pub const SERVING_LINE: &str = "epr peer: serving";

/// The crossing measure carrying completed gate runs between one steward's devices.
const GATE_VERDICT_MEASURE: &str = "gate-verdict@1";

/// The measures a record carries only because its writer asked for it to cross: `epr artifact put
/// --cross` adds [`ARTIFACT_PRODUCE_MEASURE`] and nothing else writes it. A device holding such
/// records under a policy that does not cross them is told so at `serve` start and in `status`;
/// berth and gate measures are left out because some of their kinds stay local by design.
const CROSSING_INTENT_MEASURES: [&str; 3] = [
    ARTIFACT_PRODUCE_MEASURE,
    DEV_LANDING_MEASURE,
    crate::flow::station_crossing::MEASURE,
];

/// The landing plane's measure. Of its kinds only a carry grant (the grant or void Cite) and a
/// carrier record are crossing intent here: a sibling's lander admits a carried verdict only from
/// those two, so a policy that omits them leaves every carried verdict unadmissible there. Its other
/// kinds are left out, as berth and gate measures are.
const DEV_LANDING_MEASURE: &str = "dev-landing@1";
const DEV_LANDING_INTENT_KINDS: [&str; 2] = ["grant", "carried"];

/// This device's own crossing-intent records in the flow store at `root` that `allow` withholds.
fn withheld_crossings(root: &Path, allow: &CrossingAllowList) -> PeerResult<Vec<WithheldCrossing>> {
    // A checkout with no flow log withholds nothing: the count never creates one (confirm review
    // of the Phase B fixes: serve startup created a foreign root's log here).
    if !crate::flow::plane::flows_present(root) {
        return Ok(Vec::new());
    }
    let store = crate::flow::ledger_view::open_raw_for_crossing(root)
        .map_err(|e| PeerCliError::Peer(PeerError::FlowStore(e)))?;
    let events = store
        .events()
        .map_err(|e| PeerCliError::Peer(PeerError::FlowStore(e)))?;
    let mut withheld = allow.withheld(
        events.iter().map(|(_, event)| event),
        &CROSSING_INTENT_MEASURES,
    );
    withheld.retain(|row| {
        row.measure != DEV_LANDING_MEASURE || DEV_LANDING_INTENT_KINDS.contains(&row.kind.as_str())
    });
    Ok(withheld)
}

/// One line per withheld measure and kind, naming the policy file that omits it and the cure.
mod follow_status;
mod lane;
#[cfg(unix)]
pub(crate) mod live_host;
mod miss_export;
pub(crate) mod signed_build;
pub(crate) mod verdict_derivation;

fn withheld_lines(withheld: &[WithheldCrossing], policy: &Path) -> Vec<String> {
    withheld
        .iter()
        .map(|row| {
            format!(
                "crossing WITHHELD: {} `{}` {} record(s) of this device do not cross — {} \
                 berth.channel.crosses does not list that measure and kind, so no sibling sees \
                 them (advisory: the count includes records the policy rightly withholds); if \
                 this checkout is behind dev, restart `epr peer serve` with --policy at a current \
                 pool-policy.json",
                row.events,
                row.measure,
                row.kind,
                policy.display()
            )
        })
        .collect()
}

/// Why an `epr peer` verb could not run.
#[derive(Debug, thiserror::Error)]
pub enum PeerCliError {
    /// The device bin store could not observe this daemon.
    #[error("{0}")]
    BinStore(#[from] elohim_device_runtime::bin_store::Refusal),

    #[error("invalid arguments: {0}")]
    InvalidArguments(String),

    #[error("{0}")]
    Peer(#[from] PeerError),

    #[error("{0}")]
    Actor(#[from] ActorError),

    #[error("io: {0}")]
    Io(#[from] std::io::Error),

    #[error("json: {0}")]
    Json(#[from] serde_json::Error),

    /// The payload store refused to open (a format this epr does not link, an unmarked layout
    /// it does not recognise, a second owner).
    #[error("{0}")]
    PayloadStore(#[from] crate::payload::PayloadStoreError),

    /// This device's `epr peer serve` holds its serve lock.
    #[error(
        "epr peer serve (or another epr flow fold) is running for this device (it holds `{}`); \
         a serving daemon folds every newer head on its own — stop it, or let it fold. A second \
         endpoint on the same node id would confuse the other devices' path to this one",
        .0.display()
    )]
    Serving(PathBuf),

    /// A second `epr peer serve` lost this device's serve lock to a live holder. It exits
    /// [`EXIT_SERVE_LOCK_HELD`] with one stable line, so a supervisor coalesces repeated losses
    /// into one cause instead of restart-looping against a hand-started holder.
    #[error(
        "{SERVE_LOCK_HELD_LINE}\n  the serve lock `{}` is held by {}",
        .path.display(),
        holder_name(.holder)
    )]
    ServeLockHeld { path: PathBuf, holder: Option<u32> },
}

impl PeerCliError {
    /// The process exit code `epr peer` reports for this error: 2, except a lost serve lock.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            PeerCliError::ServeLockHeld { .. } => EXIT_SERVE_LOCK_HELD,
            _ => 2,
        }
    }
}

/// `epr peer serve` exits with this code when another process holds the device's serve lock.
/// Distinct from every other epr exit (1-4), and the refusal is one stable stderr line, so an
/// ark supervisor's same-cause key (`exited:<code>|<first stderr line>|fast:<bool>`) is
/// identical across repeated losses and its `same_cause_limit` stops the restart loop.
pub const EXIT_SERVE_LOCK_HELD: u8 = 5;

/// The refusal's first line, identical whoever holds the lock: a supervisor's same-cause key
/// reads it, so the holder (which varies) is named on the line after it.
pub const SERVE_LOCK_HELD_LINE: &str = "epr peer serve refused: another serve holds this device's \
     serve lock; one endpoint per node id — stop it first, or leave it serving (exit 5)";

/// The serve lock's holder as the refusal names it.
fn holder_name(holder: &Option<u32>) -> String {
    holder.map_or_else(
        || "a process that recorded no pid (an `epr flow fold`, or an older epr)".to_owned(),
        |pid| format!("pid {pid}"),
    )
}

pub type PeerResult<T> = Result<T, PeerCliError>;

pub fn usage() -> String {
    "usage: epr peer <\n  \
     live-host issue [HOST_DID ...] | live-host delegate COLLECTIVE SLOTS DAYS HOST_DID ... [--readers DID ...] | live-host install FILE | live-host contribute SLOTS | live-host status | live-host evidence\n  \
     | lane-stage --peer ALWAYS_ON_DID [--peer ALWAYS_ON_DID ...] [--root DIR] (publish reversible readiness)\n  \
     | lane-status [--json] (read signed stages, holds, drain and current revision)\n  \
     | lane-unstage [--root DIR] (withdraw local readiness)\n  \
     | lane-freeze --peer ALWAYS_ON_DID [--peer ALWAYS_ON_DID ...] [--root DIR] (acknowledge a staged dev-integration revision)\n  \
     | id [--json]\n  \
     | serve [--check] [--root DIR] [--handle H] [--listen IP:PORT] \
     [--peer NODE_ID@IP:PORT]... [--policy PATH] [--payload-store DIR] [--install-root DIR]... \
     [--json] \
     (the device peer: the tier ALPN over this device's channel tree, the artifacts of its \
     payload store that berth.artifacts.serves grants, and the steward topic, admitted devices \
     only; runs until stopped. The payload store is --payload-store, else EPR_PAYLOAD_STORE, \
     else $XDG_DATA_HOME/epr/payload. A fetch `epr artifact fetch` queues installs only under an \
     --install-root, EPR_INSTALL_ROOTS, or a mesh-bin directory under the cargo pool. --check validates its read-only start floor; \
     EPR_PEER_RELAYS accepts comma-separated relay URLs (or n0); off disables relaying. \
     --peer names a device's direct address when there \
     is none. Exits 5 when another process holds this device's serve lock)\n  \
     | status [--root DIR] [--handle H] [--json] \
     (one line per admitted device: its last folded head, its age and the events folded)\n  \
     | leases [--root DIR] [--handle H] [--policy PATH] [--rebuild] [--json] \
     (the steward lease view: per steward-scoped resource, effective | pending | unconfirmed | \
     held_by, read from the flow store and the head table; exits non-zero only when it cannot \
     be computed. --rebuild reads the whole store again, compares what was kept from earlier calls \
     with it and keeps the result: agree | differ | no kept file | kept file not usable, and \
     exits 6 on differ)\n  \
     | verdicts --project P --closure K [--root DIR] [--handle H] [--json] \
     (completed gate verdicts folded from admitted sibling devices only)\n  \
     | artifacts --key CID [--root DIR] [--handle H] [--json] \
     (artifact-produce@1 custody records folded from admitted sibling devices for one \
     derivation key CID: device, output, manifest, bytes, commit)\n  \
     | feedback [--root DIR] [--json] (last admitted feedback summaries by device)\n  \
     | intents [--all] [--misses] [--root DIR] [--handle H] [--policy PATH] [--json] \
     (landing intents and open gate misses from this device and admitted siblings, read from the serve-recorded store)\n  \
     | miss-export [--handle H] \
     (this device's own open misses as one signed record that expires within 15 minutes; refused \
     when the serve-recorded store cannot be read)\n  \
     | miss-verify --device DID FILE|- \
     (check such a record with no store, roster or key: the device said these gates are wanted \
     until that time, which is no grant, claim or admission. Exits 1 with the reason when refused)>"
        .to_string()
}

/// Entry point for `epr peer …`.
pub fn run(args: &[String]) -> PeerResult<ExitCode> {
    match args.first().map(String::as_str) {
        Some("--help" | "-h" | "help") => {
            println!("{}", usage());
            Ok(ExitCode::SUCCESS)
        }
        #[cfg(unix)]
        Some("live-host") => live_host::run(&args[1..]),
        Some("id") => id(&Options::parse(&args[1..])?),
        Some("serve") => serve(Options::parse(&args[1..])?),
        Some("status") => status(&Options::parse(&args[1..])?),
        Some(verb @ ("lane-stage" | "lane-freeze" | "lane-unstage")) => {
            lane::prepare(&args[1..], verb)
        }
        Some("lane-status") => lane::status(&args[1..]),
        Some("leases") => leases(&Options::parse(&args[1..])?),
        Some("verdicts") => verdicts(&Options::parse(&args[1..])?),
        Some("artifacts") => artifacts(&Options::parse(&args[1..])?),
        #[cfg(feature = "feedback-readings")]
        Some("feedback") => {
            let options = Options::parse(&args[1..])?;
            let report = crate::feedback::summary::report(&options.root)
                .map_err(|e| PeerCliError::InvalidArguments(e.to_string()))?;
            if options.json {
                println!("{report}");
            } else {
                println!("{}", serde_json::to_string_pretty(&report)?);
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("intents") => intents(&Options::parse(&args[1..])?),
        Some("miss-export") => miss_export::export(&Options::parse(&args[1..])?),
        Some("miss-verify") => miss_export::check(&args[1..]),
        Some(other) => Err(PeerCliError::InvalidArguments(format!(
            "unknown peer verb `{other}`{}\n{}",
            crate::hint::did_you_mean(
                other,
                "epr peer",
                &[
                    "id",
                    "serve",
                    "status",
                    "leases",
                    "lane-status",
                    "lane-unstage",
                    "lane-stage",
                    "lane-freeze",
                    "verdicts",
                    "artifacts",
                    "intents",
                    "miss-export",
                    "miss-verify",
                    "feedback",
                ],
            ),
            usage()
        ))),
        None => Err(PeerCliError::InvalidArguments(usage())),
    }
}

/// The options every `epr peer` verb (and `epr flow fold`) reads.
#[derive(Debug, Default)]
pub struct Options {
    pub root: PathBuf,
    pub handle: Option<String>,
    pub listen: Option<SocketAddrV4>,
    pub peers: Vec<String>,
    pub policy: Option<PathBuf>,
    /// `serve`'s payload store directory (`--payload-store`).
    pub payload_store: Option<PathBuf>,
    /// `serve`'s extra install roots for queued fetches (`--install-root`, repeatable).
    pub install_roots: Vec<PathBuf>,
    pub project: Option<String>,
    pub closure: Option<String>,
    /// `artifacts`' derivation key CID (`--key`).
    pub key: Option<String>,
    pub json: bool,
    pub all: bool,
    /// Render only open landing-gate misses.
    pub misses: bool,
    /// Validate the serve start floor without taking the lock, binding, or writing.
    pub check: bool,
    /// `leases` reads the whole store again and says whether the kept one agreed.
    pub rebuild: bool,
    /// Whether `--root` was given: a serve of another checkout than the one the command runs in
    /// is refused before the daemon starts (station-records-cross design §7; final review of
    /// 92d865561d). A `--check` reads only and still answers for any root.
    pub root_given: bool,
}

impl Options {
    fn parse(args: &[String]) -> PeerResult<Options> {
        let mut options = Options {
            root: PathBuf::from("."),
            ..Options::default()
        };
        let mut i = 0;
        while i < args.len() {
            let flag = args[i].as_str();
            if matches!(
                flag,
                "--json" | "--check" | "--all" | "--misses" | "--rebuild"
            ) {
                if flag == "--json" {
                    options.json = true;
                } else if flag == "--all" {
                    options.all = true;
                } else if flag == "--misses" {
                    options.misses = true;
                } else if flag == "--rebuild" {
                    options.rebuild = true;
                } else {
                    options.check = true;
                }
                i += 1;
                continue;
            }
            let value = args.get(i + 1).cloned().ok_or_else(|| {
                PeerCliError::InvalidArguments(format!("{flag} needs a value\n{}", usage()))
            })?;
            match flag {
                "--root" => {
                    options.root = PathBuf::from(value);
                    options.root_given = true;
                }
                "--handle" => options.handle = Some(value),
                "--policy" => options.policy = Some(PathBuf::from(value)),
                "--payload-store" => options.payload_store = Some(PathBuf::from(value)),
                "--install-root" => options.install_roots.push(PathBuf::from(value)),
                "--project" => options.project = Some(value),
                "--closure" => options.closure = Some(value),
                "--key" => options.key = Some(value),
                "--peer" => options.peers.push(value),
                "--listen" => {
                    options.listen = Some(value.parse().map_err(|e| {
                        PeerCliError::InvalidArguments(format!("--listen {value}: {e}"))
                    })?);
                }
                other => {
                    return Err(PeerCliError::InvalidArguments(format!(
                        "unknown peer argument `{other}`\n{}",
                        usage()
                    )))
                }
            }
            i += 2;
        }
        options.root = std::fs::canonicalize(&options.root).unwrap_or(options.root);
        Ok(options)
    }
}

/// `$XDG_CONFIG_HOME/epr/peer` (or `$HOME/.config/epr/peer`): the iroh key and the head table.
pub fn peer_dir() -> PeerResult<PathBuf> {
    let non_empty = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let config_home = match non_empty("XDG_CONFIG_HOME").map(PathBuf::from) {
        Some(xdg) if xdg.is_absolute() => xdg,
        _ => non_empty("HOME")
            .map(|home| PathBuf::from(home).join(".config"))
            .ok_or_else(|| {
                PeerCliError::InvalidArguments(
                    "no peer directory: XDG_CONFIG_HOME and HOME are both unset".into(),
                )
            })?,
    };
    Ok(config_home.join("epr").join("peer"))
}

/// The lock `epr peer serve` holds on `<peer dir>/serve.lock` for its whole life, so no second
/// endpoint ever answers on this device's node id beside it: `epr flow fold` and a second
/// `serve` refuse while it is held. Released when dropped (and by the kernel when the process
/// ends, however it ends).
#[derive(Debug)]
pub struct ServeLock {
    held: elohim_device_runtime::flock::Flock,
}

impl ServeLock {
    /// The lock file's name inside the peer directory.
    pub const FILE_NAME: &'static str = "serve.lock";

    /// Take the lock after briefly allowing a momentary status probe to finish.
    ///
    /// # Errors
    ///
    /// [`PeerCliError::Serving`] when another process holds it; [`PeerCliError::Io`] when the
    /// file cannot be opened or locked.
    pub fn acquire(peer_dir: &Path) -> PeerResult<ServeLock> {
        Self::acquire_within(peer_dir, std::time::Duration::from_millis(5 * 20))
    }

    fn acquire_within(peer_dir: &Path, patience: std::time::Duration) -> PeerResult<ServeLock> {
        std::fs::create_dir_all(peer_dir)?;
        let path = peer_dir.join(Self::FILE_NAME);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;
        // A status read (`epr device status`) probes this lock with a momentary shared flock.
        // Brief patience keeps that probe from reading as a live daemon to a starting `serve`;
        // a real daemon holds it for its whole life, so the wait ends in `Serving`.
        match elohim_device_runtime::flock::Flock::exclusive_within(
            file,
            patience,
            std::time::Duration::from_millis(20),
        )? {
            Ok(held) => Ok(ServeLock { held }),
            Err(_) => Err(PeerCliError::Serving(path)),
        }
    }

    /// Record this process as the lock's holder (`<pid> <start time>`), so a second `serve`
    /// can name it. Written into the held file itself, which only the holder may rewrite.
    ///
    /// # Errors
    ///
    /// [`PeerCliError::Io`] when the lock file cannot be rewritten.
    pub fn record_holder(&self) -> PeerResult<()> {
        use std::io::Write;
        let pid = std::process::id();
        let start = elohim_device_runtime::session::process_start_time(
            &elohim_device_runtime::session::proc_root(),
            pid,
        );
        self.held.file().set_len(0)?;
        let mut file = self.held.file();
        match start {
            Some(start) => writeln!(file, "{pid} {start}")?,
            None => writeln!(file, "{pid}")?,
        }
        Ok(())
    }

    /// The live process a `serve` recorded as this lock's holder, if any. Only a full
    /// `<pid> <start time>` record whose start time still matches names a holder: a dead holder,
    /// a reused pid, a pid-only or unreadable record names nobody.
    #[must_use]
    pub fn holder(peer_dir: &Path) -> Option<u32> {
        Self::holder_in(peer_dir, &elohim_device_runtime::session::proc_root())
    }

    fn holder_in(peer_dir: &Path, proc_root: &Path) -> Option<u32> {
        let text = std::fs::read_to_string(peer_dir.join(Self::FILE_NAME)).ok()?;
        let mut fields = text.split_whitespace();
        let pid: u32 = fields.next()?.parse().ok()?;
        let recorded = fields.next()?;
        if fields.next().is_some() {
            return None;
        }
        let now = elohim_device_runtime::session::process_start_time(proc_root, pid)?;
        (recorded == now.to_string()).then_some(pid)
    }

    /// Whether a daemon holds this device's serve lock now: `Some(true)` when it is held,
    /// `Some(false)` when it is free, `None` when the lock could not be probed. The probe takes
    /// the lock without waiting and drops it at once, so it never keeps a daemon from starting.
    #[must_use]
    pub fn held(peer_dir: &Path) -> Option<bool> {
        match ServeLock::acquire(peer_dir) {
            Ok(_probe) => Some(false),
            Err(PeerCliError::Serving(_)) => Some(true),
            Err(_) => None,
        }
    }
}

/// This device as a member of its lineage: its device key, its lineage and its peer directory.
pub struct Device {
    pub key: DeviceKey,
    pub lineage: StewardLineage,
    pub peer_dir: PathBuf,
}

impl fmt::Debug for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Device")
            .field("did", &self.key.did_key())
            .field("lineage", &self.lineage)
            .finish_non_exhaustive()
    }
}

impl Device {
    /// This device's existing key (never minted here), the lineage it stands on in the checkout
    /// at `root`, and its peer directory.
    pub fn open(root: &Path, handle: Option<&str>) -> PeerResult<Device> {
        let key_file = device_key::resolve_path()?;
        let key = DeviceKey::load(&key_file).map_err(|e| {
            PeerCliError::InvalidArguments(format!(
                "this device has no device key ({e}) — enroll it first with `epr actor witness` \
                 or `epr actor device enroll`"
            ))
        })?;
        let lineage = steward_lineage(root, handle, &key.did_key(), &key_file)?;
        Ok(Device {
            key,
            lineage,
            peer_dir: peer_dir()?,
        })
    }

    /// Admission for this lineage, read from the roster in this checkout.
    pub fn admission(&self) -> PeerResult<Admission> {
        let rows = roster_rows_from_file(&self.lineage.roster)?;
        Ok(Admission::from_roster(
            &rows,
            &self.lineage.chain_root,
            &verifier(),
        ))
    }
}

/// The device-key verifier heads and roster rows are checked with.
pub fn verifier() -> impl Fn(&str, &[u8], &[u8]) -> bool + Send + Sync + 'static {
    |did: &str, message: &[u8], signature: &[u8]| device_key::verify(did, message, signature)
}

/// The crossing allow-list `options` names, or the checkout's pool-policy.json.
pub fn allow_list(options: &Options) -> PeerResult<CrossingAllowList> {
    let path = options
        .policy
        .clone()
        .unwrap_or_else(|| options.root.join(POLICY_REL));
    Ok(CrossingAllowList::from_policy_file(
        &path,
        &crate::flow::station_crossing::shape_registry(),
    )?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct IdOutcome {
    node_id: String,
    key_dir: PathBuf,
}

fn id(options: &Options) -> PeerResult<ExitCode> {
    let dir = peer_dir()?;
    let key = PeerKey::load_or_generate(&dir)?;
    if options.json {
        let outcome = IdOutcome {
            node_id: key.node_id().to_string(),
            key_dir: dir,
        };
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        println!("{}", key.node_id());
    }
    Ok(ExitCode::SUCCESS)
}

fn runtime() -> PeerResult<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServeCheckOutcome {
    ok: bool,
    executable_cid: String,
    device: String,
    node_id: String,
    heads: &'static str,
    flows: &'static str,
    rules_digest: String,
    rules: &'static str,
    loaded_rules_digest: Option<String>,
    /// Shaped measures the policy lists whose validator this binary does not register.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing_shapes: Vec<String>,
    /// Station records in the store with no crossing event, counted without writing (design §7).
    #[serde(skip_serializing_if = "Option::is_none")]
    station_records_uncrossed: Option<usize>,
    /// `layout <field> = <path> (<origin>)` lines, then any `layout-override-differs` line.
    layout: Vec<String>,
    /// Where a queued fetch may install.
    install: String,
    /// What the check noted without refusing (an exercise step that answered wrongly).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServeCheckRefusal<'a> {
    ok: bool,
    kind: &'a str,
    reason: String,
}

enum ServeCheckDeviceError {
    NotADevice(PeerCliError),
    Invalid(PeerCliError),
}

fn validate_rosters_for_check(root: &Path) -> PeerResult<()> {
    let directory = root.join(".eprfs/status/participants");
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(PeerCliError::Io(error)),
    };
    for entry in entries {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            let bytes = std::fs::read(&path)?;
            if !bytes.is_empty() && !bytes.ends_with(b"\n") {
                return Err(PeerCliError::InvalidArguments(format!(
                    "roster `{}` has an unterminated record; bytes preserved, repair requires \
                     review",
                    path.display()
                )));
            }
            roster_rows_from_file(&path)?;
        }
    }
    Ok(())
}

fn device_for_check(options: &Options) -> Result<Device, ServeCheckDeviceError> {
    let key_file = device_key::resolve_path().map_err(|error| {
        let missing = error.kind() == std::io::ErrorKind::NotFound;
        let error = PeerCliError::InvalidArguments(format!(
            "this device has no device key ({error}) — enroll it first with `epr actor witness` \
             or `epr actor device enroll`"
        ));
        if missing {
            ServeCheckDeviceError::NotADevice(error)
        } else {
            ServeCheckDeviceError::Invalid(error)
        }
    })?;
    let key = DeviceKey::load(&key_file).map_err(|error| {
        let missing = error.kind() == std::io::ErrorKind::NotFound;
        let error = PeerCliError::InvalidArguments(format!(
            "this device has no device key ({error}) — enroll it first with `epr actor witness` \
             or `epr actor device enroll`"
        ));
        if missing {
            ServeCheckDeviceError::NotADevice(error)
        } else {
            ServeCheckDeviceError::Invalid(error)
        }
    })?;
    let did = key.did_key();
    if options.handle.is_none() {
        validate_rosters_for_check(&options.root).map_err(ServeCheckDeviceError::Invalid)?;
    }
    let lineage = steward_lineage(&options.root, options.handle.as_deref(), &did, &key_file)
        .map_err(|error| {
            let absent = matches!(&error, ActorError::InvalidArguments(_))
                && matches!(
                    channel_standing(&options.root, options.handle.as_deref(), &did),
                    Ok(ChannelStanding::NotADevice(_) | ChannelStanding::Revoked { .. })
                );
            let error = PeerCliError::Actor(error);
            if absent {
                ServeCheckDeviceError::NotADevice(error)
            } else {
                ServeCheckDeviceError::Invalid(error)
            }
        })?;
    let peer_dir = peer_dir().map_err(ServeCheckDeviceError::Invalid)?;
    Ok(Device {
        key,
        lineage,
        peer_dir,
    })
}

fn peer_key(device: &Device) -> PeerResult<PeerKey> {
    let did = device.key.did_key();
    let admission = device.admission()?;
    let expected = admission.node_for(&did).ok_or_else(|| {
        PeerCliError::InvalidArguments(format!(
            "peer-key-mismatch: {}'s roster names no admitted peer key for this device; expected \
             a PeerEndpoint row before serving from `{}`",
            device.lineage.handle,
            device.peer_dir.display()
        ))
    })?;
    let key = PeerKey::load(&device.peer_dir).map_err(|error| {
        PeerCliError::InvalidArguments(format!(
            "peer-key-mismatch: roster node {expected}, peer dir `{}` has no matching key \
             ({error}); run `epr peer id`, then replace the PeerEndpoint row deliberately",
            device.peer_dir.display()
        ))
    })?;
    let actual = key.node_id();
    if actual != expected {
        return Err(PeerCliError::InvalidArguments(format!(
            "peer-key-mismatch: roster node {expected}, peer dir `{}` holds node {actual}; \
             restore the declared key or replace the PeerEndpoint row deliberately",
            device.peer_dir.display()
        )));
    }
    Ok(key)
}

fn checked_executable() -> PeerResult<String> {
    let executable = std::env::current_exe()?;
    let store = crate::bin::daemon_store()?;
    let cid = store.executable_cid(&executable)?;
    let explicit_candidate = std::env::var_os("EPR_BIN")
        .as_deref()
        .map(Path::new)
        .and_then(|path| path.canonicalize().ok())
        .zip(executable.canonicalize().ok())
        .is_some_and(|(candidate, running)| candidate == running);
    if !explicit_candidate && !store.verified(&cid) {
        return Err(PeerCliError::InvalidArguments(format!(
            "exec-floor: running executable `{}` is neither a verified epr release nor the exact \
             EPR_BIN candidate",
            executable.display()
        )));
    }
    Ok(cid)
}

fn flow_store_probe(root: &Path) -> PeerResult<&'static str> {
    crate::flow::ledger_view::LocalFlowStore::probe(root)
        .map(|present| if present { "readable" } else { "absent" })
        .map_err(|error| PeerCliError::Peer(PeerError::FlowStore(error)))
}

fn check_refusal(
    options: &Options,
    code: u8,
    kind: &str,
    error: impl fmt::Display,
) -> PeerResult<ExitCode> {
    let reason = error.to_string();
    if options.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&ServeCheckRefusal {
                ok: false,
                kind,
                reason,
            })?
        );
    } else {
        eprintln!("REFUSED {kind}: {reason}");
    }
    Ok(ExitCode::from(code))
}

/// The note a failed exercise step leaves on `peer serve --check`. A step that traps never gets
/// here: the check dies by signal, and the landing that ran it refuses the candidate. A step that
/// returns a failure (a wrong answer, or key generation refused because the operating system had
/// no randomness to give) is not evidence that this CPU cannot run the release, so it is a note
/// and never a reason for a device to stop serving.
fn exercise_note(
    outcome: Result<crate::exercise::Exercised, crate::exercise::Failure>,
) -> Option<String> {
    outcome
        .err()
        .map(|failure| format!("exercise-failed: {failure}; the check goes on"))
}

fn serve_check(options: &Options) -> PeerResult<ExitCode> {
    serve_check_with(options, &crate::exercise::run)
}

/// `epr peer serve --check` with its bundled-C exercise supplied: `epr` passes
/// [`crate::exercise::run`]; the crate's own tests pass the outcome they need to observe. It is
/// crate-private, so neither a switch in the released binary nor a library caller can skip or
/// fake the exercise.
pub(crate) fn serve_check_with(
    options: &Options,
    exercise: &dyn Fn() -> Result<crate::exercise::Exercised, crate::exercise::Failure>,
) -> PeerResult<ExitCode> {
    // First, before the exec floor and before the not-a-device return: this release's own C runs
    // here, so a candidate built for a CPU this device lacks dies before it can become current.
    let notes: Vec<String> = exercise_note(exercise()).into_iter().collect();
    for note in &notes {
        eprintln!("note {note}");
    }
    let executable_cid = match checked_executable() {
        Ok(cid) => cid,
        Err(error) => return check_refusal(options, 1, "exec-floor", error),
    };
    let device = match device_for_check(options) {
        Ok(device) => device,
        Err(ServeCheckDeviceError::NotADevice(error)) => {
            return check_refusal(options, 3, "not-a-device", error)
        }
        Err(ServeCheckDeviceError::Invalid(error)) => {
            return check_refusal(options, 1, "invalid-device-state", error)
        }
    };
    let key = match peer_key(&device) {
        Ok(key) => key,
        Err(error) => return check_refusal(options, 1, "peer-key-mismatch", error),
    };
    let heads_path = device.peer_dir.join(HeadTable::FILE_NAME);
    let heads = if heads_path.is_file() {
        "readable"
    } else {
        "absent"
    };
    let table = match HeadTable::load(&device.peer_dir) {
        Ok(table) => table,
        Err(error) => return check_refusal(options, 1, "heads-invalid", error),
    };
    let flows = match flow_store_probe(&options.root) {
        Ok(state) => state,
        Err(error) => return check_refusal(options, 1, "flows-unreadable", error),
    };
    let policy = options
        .policy
        .clone()
        .unwrap_or_else(|| options.root.join(POLICY_REL));
    let rules =
        match Rules::from_policy_file(&policy, &crate::flow::station_crossing::shape_registry()) {
            Ok(rules) => rules,
            Err(error) => return check_refusal(options, 1, "policy-invalid", error),
        };
    let digest = rules.digest();
    let missing_shapes = missing_shape_lines(rules.allow());
    let station_records_uncrossed = crate::flow::station_crossing::repair_at(
        &options.root,
        &device.key.did_key(),
        crate::flow::station_crossing::Mode::Check,
    )
    .ok()
    .map(|repair| repair.missing);
    let loaded_rules_digest = table.rules.as_ref().map(|state| state.digest.to_string());
    let rules_state = match table.rules.as_ref() {
        Some(loaded) if loaded.digest.as_str() != digest.as_str() => "skew",
        Some(_) => "match",
        None => "unrecorded",
    };
    // The destinations launch writes, named and checked before launch (nothing is created).
    let layout = match elohim_device_runtime::layout::resolve() {
        Ok(layout) => layout,
        Err(error) => return check_refusal(options, 1, &error.kind, error.detail),
    };
    let store = match crate::bin::daemon_store() {
        Ok(store) => store,
        Err(error) => return check_refusal(options, 1, &error.kind, error.detail),
    };
    if let Err(error) = elohim_device_runtime::layout::check_creatable("binStore", store.root()) {
        return check_refusal(options, 1, &error.kind, error.detail);
    }
    let install = install_scope(options, &layout);
    if install_is_empty(&install) {
        return check_refusal(options, 1, INSTALL_MISSING, install_missing());
    }
    for root in &install.roots {
        if let Err(error) = elohim_device_runtime::layout::check_creatable("installRoot", root) {
            return check_refusal(options, 1, &error.kind, error.detail);
        }
    }
    let outcome = ServeCheckOutcome {
        ok: true,
        layout: layout.lines(),
        install: describe_install(&install),
        notes,
        executable_cid,
        device: device.key.did_key(),
        node_id: key.node_id().to_string(),
        heads,
        flows,
        rules_digest: digest.to_string(),
        rules: rules_state,
        loaded_rules_digest,
        missing_shapes,
        station_records_uncrossed,
    };
    if options.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        println!("check: ok");
        println!("executable: {}", outcome.executable_cid);
        println!("device: {}", short(&outcome.device));
        println!("peer: {}", outcome.node_id);
        println!("heads: {}", outcome.heads);
        println!("flows: {}", outcome.flows);
        match outcome.loaded_rules_digest.as_deref() {
            Some(loaded) if outcome.rules == "skew" => println!(
                "rules: skew (policy {}, loaded {})",
                outcome.rules_digest, loaded
            ),
            _ => println!("rules: {} ({})", outcome.rules, outcome.rules_digest),
        }
        for line in &outcome.layout {
            println!("{line}");
        }
        println!("install: {}", outcome.install);
        for line in &outcome.missing_shapes {
            println!("{line}");
        }
        if let Some(uncrossed) = outcome.station_records_uncrossed {
            println!("station records without a crossing event: {uncrossed}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn termination() -> impl std::future::Future<Output = ()> {
    use tokio::signal::unix::{signal, SignalKind};

    let signals = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    );
    async move {
        match signals {
            (Ok(mut terminate), Ok(mut interrupt)) => {
                tokio::select! {
                    _ = terminate.recv() => {}
                    _ = interrupt.recv() => {}
                }
            }
            _ => std::future::pending::<()>().await,
        }
    }
}

/// The environment variable naming `epr peer serve`'s payload store directory.
pub const PAYLOAD_STORE_ENV: &str = "EPR_PAYLOAD_STORE";

/// The file in the peer directory naming the payload store the serving daemon serves.
pub const PAYLOAD_STORE_RECORD: &str = "payload-store";

/// The environment variable naming extra install roots for queued fetches (`:`-separated).
pub const INSTALL_ROOTS_ENV: &str = "EPR_INSTALL_ROOTS";

/// Where this daemon's queued fetches may install: every `--install-root`, every root in
/// [`INSTALL_ROOTS_ENV`], the device's `<bin_store>/incoming`, and a `mesh-bin` directory
/// under the cargo pool, all from the device layout ([`elohim_device_runtime::layout`]).
fn install_scope(options: &Options, layout: &DeviceLayout) -> eprfs_peer::InstallScope {
    let mut roots = options.install_roots.clone();
    if let Some(extra) = std::env::var_os(INSTALL_ROOTS_ENV) {
        roots.extend(std::env::split_paths(&extra).filter(|p| p.is_absolute()));
    }
    roots.extend(layout.incoming().ok());
    eprfs_peer::InstallScope {
        roots,
        mesh_bin_pool: layout.cargo_pool().map(Path::to_owned),
    }
}

/// The destination refusal both `serve --check` and `serve` report for an empty scope.
const INSTALL_MISSING: &str = "install-destination-missing";

fn install_missing() -> String {
    "a queued fetch could install nowhere: no --install-root, no EPR_INSTALL_ROOTS, no bin-store \
     (set BIN_STORE, XDG_DATA_HOME or HOME) and no cargo pool"
        .into()
}

fn install_is_empty(scope: &eprfs_peer::InstallScope) -> bool {
    scope.roots.is_empty() && scope.mesh_bin_pool.is_none()
}

fn describe_install(scope: &eprfs_peer::InstallScope) -> String {
    let mut places: Vec<String> = scope
        .roots
        .iter()
        .map(|root| root.display().to_string())
        .collect();
    if let Some(pool) = &scope.mesh_bin_pool {
        places.push(format!("{}/**/mesh-bin", pool.display()));
    }
    if places.is_empty() {
        "nowhere (no install root, no cargo pool)".into()
    } else {
        places.join(", ")
    }
}

/// `serve`'s payload store: `--payload-store`, else [`PAYLOAD_STORE_ENV`], else
/// `$XDG_DATA_HOME/epr/payload` (`$HOME/.local/share/epr/payload` when unset).
pub(crate) fn payload_store_dir(options: &Options) -> PeerResult<PathBuf> {
    if let Some(dir) = &options.payload_store {
        return Ok(dir.clone());
    }
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(dir) = set(PAYLOAD_STORE_ENV) {
        return Ok(PathBuf::from(dir));
    }
    let data = set("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or_else(|| {
            PeerCliError::InvalidArguments(format!(
                "no payload store: pass --payload-store or set {PAYLOAD_STORE_ENV}, XDG_DATA_HOME \
                 or HOME"
            ))
        })?;
    Ok(data.join("epr").join("payload"))
}

fn serve(options: Options) -> PeerResult<ExitCode> {
    if options.check {
        return serve_check(&options);
    }
    // A `--root` naming another checkout is refused before anything opens, creates or records:
    // daemon startup opens (and can create) the served root's flow log, and that store is the
    // other checkout's to serve (review of 592cddbc25, finding 3; final review of 92d865561d).
    if options.root_given && !is_this_checkout(&options.root) {
        return Err(PeerCliError::InvalidArguments(format!(
            "--root {} names another checkout than the one this command runs in; serve it from \
             that checkout (run epr peer serve there); nothing was opened or recorded",
            options.root.display()
        )));
    }
    // The daemon opens (and can create) the flow log at the root it is handed, through its own
    // opener: hand it the device store, so a serve run from a linked worktree never writes the
    // worktree's removable log (placement design §2.3). An unresolvable link refuses here.
    let flow_root = crate::flow::plane::store_root(&options.root)?;
    let device = Device::open(&options.root, options.handle.as_deref())?;
    let key = peer_key(&device)?;
    // The lock comes before anything that prints or records: a serve that loses it leaves no
    // daemon lease behind, and its refusal is its first stderr line (the line a supervisor's
    // same-cause key reads). The key guard above still refuses a stranger device first.
    let serving = match ServeLock::acquire(&device.peer_dir) {
        Ok(serving) => serving,
        Err(PeerCliError::Serving(path)) => {
            return Err(PeerCliError::ServeLockHeld {
                path,
                holder: ServeLock::holder(&device.peer_dir),
            })
        }
        Err(error) => return Err(error),
    };
    serving.record_holder()?;
    let policy = options
        .policy
        .clone()
        .unwrap_or_else(|| options.root.join(POLICY_REL));
    let rules = Rules::from_policy_file(&policy, &crate::flow::station_crossing::shape_registry())?;
    let peers = options
        .peers
        .iter()
        .map(|arg| peer_from_arg(arg))
        .collect::<Result<Vec<_>, _>>()?;
    let relay = relay_from_env()?;
    crate::bin::daemon_store()?.record_running_daemon(
        &std::env::current_exe()?,
        std::process::id(),
        &crate::bin::daemon_proc_root(),
        std::env::var_os("EPR_BIN")
            .as_deref()
            .map(std::path::Path::new),
    )?;
    // `serving` holds the lock until this function returns.
    // The payload store this daemon serves, recorded where `epr artifact put` checks it writes the
    // same one (artifact-store review M9).
    let payload_dir = payload_store_dir(&options)?;
    // The runtime the daemon runs on: a blob-store payload backend is opened inside it, since its
    // filesystem work runs on that runtime's blocking pool.
    let runtime = runtime()?;
    let payload = runtime.block_on(crate::payload::open_payload_store(
        &payload_dir,
        crate::payload::Access::Owner,
    ))?;
    eprintln!(
        "epr peer: payload store {} ({})",
        payload.root.display(),
        payload.format
    );
    let payload = payload.store;
    let payload_dir = std::fs::canonicalize(&payload_dir)?;
    std::fs::write(
        device.peer_dir.join(PAYLOAD_STORE_RECORD),
        format!("{}\n", payload_dir.display()),
    )?;
    let layout = elohim_device_runtime::layout::resolve()?;
    for line in &layout.differs {
        eprintln!("epr peer: {}", line.line());
    }
    let install = install_scope(&options, &layout);
    if install_is_empty(&install) {
        return Err(PeerCliError::InvalidArguments(format!(
            "{INSTALL_MISSING}: {}",
            install_missing()
        )));
    }
    // An install root must exist to admit anything; the incoming directory is the daemon's own.
    if let Ok(incoming) = layout.incoming() {
        std::fs::create_dir_all(&incoming)?;
    }
    eprintln!(
        "epr peer: a queued fetch installs only under {}",
        describe_install(&install)
    );
    if rules.allow().is_empty() {
        eprintln!(
            "epr peer: the crossing allow-list is empty — only a stop on peer landing crosses until \
             {POLICY_REL} declares berth.channel.crosses"
        );
    }
    for line in missing_shape_lines(rules.allow()) {
        eprintln!("epr peer: {line}");
    }
    // A warning, never a refusal: the daemon still serves what the policy does cross.
    match withheld_crossings(&options.root, rules.allow()) {
        Ok(withheld) => {
            for line in withheld_lines(&withheld, &policy) {
                eprintln!("epr peer: {line}");
            }
        }
        Err(error) => eprintln!("epr peer: withheld crossings not checked: {error}"),
    }
    let did = device.key.did_key();
    #[cfg(unix)]
    let (live, publish) = {
        let repo = crate::flow::repository_agent(&options.root).ok();
        let pair = repo.map(|r| {
            let (mut opts, publisher) = eprfs_peer::live::Options::new(r.0);
            live_host::configure(&mut opts, &device, &options.root);
            (opts, publisher)
        });
        pair.unzip()
    };
    #[cfg(unix)]
    let mooring_limit = std::fs::read(&policy)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v["berth"]["mooring_ttl_s"].as_u64())
        .unwrap_or(10800);
    let signer_key = Arc::new(device.key);
    let statement_key = Arc::clone(&signer_key);
    let projection_key = Arc::clone(&signer_key);
    let binding_slot = Arc::new(eprfs_peer::BindingSlot::with_projection(
        move |base, records| {
            // Only durable, explicitly shared offers. The live-session plane owns passing state.
            #[cfg(unix)]
            if let Some(publisher) = &publish {
                publisher.update(crate::flow::presence::live::work_focus(
                    records,
                    mooring_limit,
                ));
            }
            let disclosure = crate::flow::presence::disclosure(records)?;
            let mut statement = crate::flow::station_crossing::SignedStatement::verified(
                base,
                &projection_key.did_key(),
            )
            .ok()?
            .statement;
            statement.awareness_v1 = Some(disclosure);
            let bytes = statement.sign(|m| projection_key.sign(m)).to_bytes();
            (bytes.len() <= eprfs_peer::MAX_BINDING_BYTES).then_some(bytes)
        },
    ));
    let sink_root = options.root.clone();
    let sink_roster = device.lineage.roster.clone();
    let sink_chain_root = device.lineage.chain_root.clone();
    let binding_sink: Arc<eprfs_peer::BindingSink> =
        Arc::new(move |seen: &eprfs_peer::BindingSeen<'_>| {
            // Called only for a complete fold of a head the channel accepted (§6); the cache keeps
            // only a higher seq.
            if let Err(error) = crate::flow::station_crossing::cache_statement(
                &sink_root,
                seen.device,
                seen.seq,
                &seen.root.to_string(),
                seen.bytes,
                Some((&sink_roster, &sink_chain_root)),
            ) {
                eprintln!(
                    "epr peer: serve statement from {} not cached: {error}",
                    short(seen.device)
                );
            }
        });
    #[cfg(feature = "feedback-readings")]
    let feedback_policy = rules
        .allow()
        .shape_enabled("feedback-claim@1")
        .then(|| policy.clone());
    let config = PeerConfig {
        key,
        device: did.clone(),
        chain_root: device.lineage.chain_root.clone(),
        flow_root,
        roster: device.lineage.roster.clone(),
        state_dir: device.peer_dir.clone(),
        rules,
        policy: Some(policy),
        relay,
        listen: options.listen,
        peers,
        signer: Arc::new(move |message: &[u8]| signer_key.sign(message)),
        verifier: Arc::new(verifier()),
        // Never `eprintln!`: it panics when the line cannot be written, as on a full disk.
        log: Arc::new(|line: &str| {
            use std::io::Write as _;
            let _ = writeln!(std::io::stderr(), "epr peer: {line}");
        }),
        payload_store: Some(payload),
        install,
        shapes: crate::flow::station_crossing::shape_registry(),
        binding: eprfs_peer::BindingHooks {
            own: Some(Arc::clone(&binding_slot)),
            sink: Some(binding_sink),
        },
    };
    let chain_root = device.lineage.chain_root.clone();
    let peer_dir = device.peer_dir.clone();
    runtime.block_on(async move {
        let mut daemon = PeerDaemon::start_with_variants(
            config,
            crate::artifact::variants::check_request,
            #[cfg(unix)]
            live,
        )
        .await?;
        #[cfg(feature = "feedback-readings")]
        let feedback = feedback_policy.map(|policy| {
            tokio::spawn(crate::feedback::summary::serve(
                options.root.clone(),
                policy,
                device.lineage.handle.clone(),
            ))
        });
        let stop = termination();
        tokio::pin!(stop);
        let sockets: Vec<String> = daemon
            .bound_sockets()
            .iter()
            .map(ToString::to_string)
            .collect();
        println!(
            "{SERVING_LINE} {} as {} on {} for {}'s devices",
            short(&did),
            daemon.node_id(),
            sockets.join(", "),
            device.lineage.handle
        );
        // Its own thread and its own process, so nothing it does can hold this runtime.
        crate::device::updates::start_timer(&options.root);
        // The daemon has recorded the store it serves: repair the store's crossing events, then
        // sign and place the serve statement (station-records-cross design §6, §7). After the
        // serving line and off the runtime's threads: a long ledger never delays readiness, and
        // the statement reaches the channel at the next reprojection.
        let crossings = {
            let (root, did, peer_dir) = (options.root.clone(), did.clone(), peer_dir.clone());
            let (key, slot) = (Arc::clone(&statement_key), Arc::clone(&binding_slot));
            tokio::task::spawn_blocking(move || {
                serve_crossings(&root, &peer_dir, &did, &chain_root, &key, &slot)
            })
        };
        let ended = tokio::select! {
            ended = daemon.wait() => Some(ended),
            _ = &mut stop => None,
        };
        #[cfg(feature = "feedback-readings")]
        if let Some(task) = feedback {
            task.abort();
        }
        daemon.shutdown().await;
        if !crossings.is_finished() {
            eprintln!("epr peer: the station-crossing repair was still running at shutdown");
        }
        match ended {
            Some(ended) => ended.map_err(PeerCliError::Peer),
            None => Ok(()),
        }
    })?;
    Ok(ExitCode::SUCCESS)
}

/// The lines naming each shaped crossing measure whose validator this binary does not register:
/// none of such a measure crosses (station-records-cross design §4).
pub fn missing_shape_lines(allow: &CrossingAllowList) -> Vec<String> {
    allow
        .missing_shapes()
        .into_iter()
        .map(|(measure, shape)| {
            format!(
                "missing shape: {measure} is listed under berth.channel.shaped with shape \
                 `{shape}`, which this binary does not register for it — none of it crosses"
            )
        })
        .collect()
}

/// Whether `root` is the checkout the command runs in.
fn is_this_checkout(root: &Path) -> bool {
    let here = std::env::current_dir().ok().and_then(|dir| {
        let output =
            crate::process::build_command("git", &["rev-parse", "--show-toplevel"], &dir, &[])
                .output()
                .ok()?;
        output
            .status
            .success()
            .then(|| PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()))
    });
    match (here, std::fs::canonicalize(root)) {
        (Some(here), Ok(root)) => std::fs::canonicalize(here).is_ok_and(|here| here == root),
        _ => false,
    }
}

/// After the daemon recorded its store: repair the store's crossing events, then sign the serve
/// statement and place it at `channel/binding` (station-records-cross design §6, §7). A `--root`
/// naming another checkout never reaches this: [`serve`] refuses it before the daemon starts.
/// Every failure is a line, never a refusal to serve.
fn serve_crossings(
    root: &Path,
    peer_dir: &Path,
    did: &str,
    chain_root: &str,
    key: &DeviceKey,
    slot: &eprfs_peer::BindingSlot,
) {
    use crate::flow::station_crossing as crossing;
    let repair = crossing::served_store_authority_in(
        peer_dir,
        crossing::invoking_checkout().as_deref(),
        root,
    )
    .and_then(|()| crossing::repair_at(root, did, crossing::Mode::Write));
    let repair = match repair {
        Ok(repair) => repair,
        Err(error) => {
            eprintln!("epr peer: station records not crossed: {error}");
            return;
        }
    };
    let Some(incarnation) = repair.incarnation.clone() else {
        eprintln!("epr peer: this store has no incarnation yet; no serve statement is placed");
        return;
    };
    if repair.appended > 0 || repair.incarnated {
        let incarnated = if repair.incarnated {
            format!(
                ", store incarnated as {incarnation} ({} backfilled)",
                repair.backfill
            )
        } else {
            String::new()
        };
        eprintln!(
            "epr peer: station crossings: {} appended{incarnated}",
            repair.appended
        );
    }
    let repository = match crate::flow::repository_agent(root) {
        Ok(agent) => agent.0,
        Err(error) => {
            eprintln!("epr peer: no serve statement: the repository agent is unreadable: {error}");
            return;
        }
    };
    let stores =
        match crossing::record_served_store(peer_dir, &repository, chain_root, &incarnation) {
            Ok(stores) => stores,
            Err(error) => {
                eprintln!("epr peer: no serve statement: {error}");
                return;
            }
        };
    let statement = crossing::Statement {
        version: crossing::STATEMENT_VERSION.to_string(),
        device: did.to_string(),
        chain_root: chain_root.to_string(),
        repository: repository.clone(),
        stores: stores.clone(),
        lane_ready_v1: lane::ready(peer_dir, did, chain_root, &repository).unwrap_or_default(),
        awareness_v1: None,
        lane_v1: match lane::local(peer_dir, did, chain_root, &repository) {
            Ok(agreement) => agreement,
            Err(error) => {
                eprintln!("epr peer: no serve statement, cannot verify local lane freeze: {error}");
                return;
            }
        },
    }
    .sign(|message| key.sign(message));
    match slot.set(statement.to_bytes()) {
        Ok(()) => eprintln!(
            "epr peer: serve statement: {} serves {repository} stores [{}]; incarnation \
             {incarnation}",
            short(did),
            stores.join(", ")
        ),
        Err(error) => eprintln!("epr peer: serve statement not placed: {error}"),
    }
}

/// A sibling's latest signed nack is a snapshot, not a cumulative counter.
/// Quarantine and omitted CIDs cannot be attributed to an allow-list decision.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct SentDrops {
    kinds: Vec<WithheldCrossing>,
    unmatched: usize,
    truncated: bool,
}

fn sent_drops(nack: &eprfs_peer::NackLeaf, records: &[(u64, cid::Cid, FlowRecord)]) -> SentDrops {
    let mut pending: BTreeSet<_> = nack.refused.iter().map(String::as_str).collect();
    let mut counts = BTreeMap::new();
    for (_, cid, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        if pending.is_empty() {
            break;
        }
        if via_device(event).is_some() {
            continue;
        }
        if let (Some(measure), Some(kind)) =
            (one_slot(event, MEASURE_SLOT), one_slot(event, KIND_SLOT))
        {
            if pending.remove(cid.to_string().as_str()) {
                *counts.entry((measure, kind)).or_insert(0) += 1;
            }
        }
    }
    SentDrops {
        kinds: counts
            .into_iter()
            .map(|((measure, kind), events)| WithheldCrossing {
                measure: measure.into(),
                kind: kind.into(),
                events,
            })
            .collect(),
        unmatched: pending.len(),
        truncated: nack.overflowed(),
    }
}

/// One admitted device as `status` reports it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceStatus {
    device: String,
    node_id: String,
    seq: Option<u64>,
    root: Option<String>,
    /// Seconds since this device folded the head (legacy field retained for older consumers).
    age_s: Option<u64>,
    /// Seconds since any verified head was heard, including a replay (this device's clock).
    heard_age_s: Option<u64>,
    /// Seconds since a head folded new records (this device's clock).
    folded_age_s: Option<u64>,
    probe_ok: Option<bool>,
    probe_unsupported: Option<bool>,
    probe_age_s: Option<u64>,
    resubscriptions: u64,
    connection_resets: u64,
    events_folded: u64,
    /// The highest seq of this device's own heads that device has acknowledged folding.
    acked: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sent_drops: Option<SentDrops>,
    /// Whether this head's sender events have a usable complete-fold boundary.
    #[serde(skip)]
    coverage: Option<FoldCoverageState>,
    /// How full its event list is. The status schema does not hold it.
    #[serde(skip)]
    event_list: Option<eprfs_peer::EventList>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusOutcome {
    cli_cid: Option<String>,
    daemon_cids: Vec<String>,
    daemon_differs: bool,
    handle: String,
    chain_root: String,
    device: String,
    node_id: Option<String>,
    own_seq: Option<u64>,
    rules: Option<RulesStatus>,
    devices: Vec<DeviceStatus>,
    dropped: eprfs_peer::DroppedHeads,
    /// Events this receiver refused because its loaded crossing list did not admit them.
    #[serde(skip_serializing_if = "CrossingDropStatus::is_empty")]
    crossing_drops: CrossingDropStatus,
    channel: ChannelStatus,
    /// Connections this device's daemon refused, per node id, with the device the roster names
    /// for it (a contested device's old endpoint row still names it); `None` for a stranger.
    refused_connections: Vec<RefusedConnections>,
    /// Connections refused from node ids the roster does not name, in one total.
    refused_strangers: u64,
    /// This device's own crossing-intent records that the policy file the daemon loaded does
    /// not cross; empty when every one crosses or no daemon has recorded its store and rules.
    withheld_crossings: Vec<WithheldCrossing>,
    /// Shaped crossing measures the loaded policy lists whose validator this binary does not
    /// register: none of them crosses (station-records-cross design §4).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing_shapes: Vec<String>,
    /// The served store's station records that have no crossing event yet (design §7); `None`
    /// when no store is recorded or it cannot be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    station_records_uncrossed: Option<usize>,
    /// The artifact gate's exit counts over the daemon's recorded flow store, for the last
    /// `ARTIFACT_GATE_WINDOW` (K12 design §4): serves by reach, serves by method row, and outputs
    /// whose latest own custody record in the window has no reach slot. `None` when no daemon has
    /// recorded its store, or the store cannot be read.
    artifact_gate: Option<eprfs_peer::ArtifactGateCounts>,
    /// The last `epr bin follow` attempt per registered tool, from each store's private
    /// `follow.json`; `state` names never-attempted, interrupted and corrupt records apart.
    follow_outcomes: Vec<follow_status::ToolFollow>,
    /// How many stops on peer landing stand in the served store. `epr flow halts --json` holds them,
    /// so the status schema does not.
    #[serde(skip)]
    landing_halts: usize,
    /// How full this device's own event list is. The status schema does not hold it.
    #[serde(skip)]
    event_list: Option<eprfs_peer::EventList>,
}

#[derive(Debug, Default, Serialize)]
struct ChannelStatus {
    projection_failures: u64,
    last_projection_error: Option<String>,
    fold_failures: u64,
    #[serde(rename = "foldFailuresOurs")]
    fold_failures_ours: u64,
    #[serde(rename = "foldFailuresInvalid")]
    fold_failures_invalid: u64,
    #[serde(rename = "lastFoldFailure")]
    last_fold_failure: Option<FoldFailureStatus>,
    oversized_events: u64,
    over_budget_folds: u64,
    refused_connections: BTreeMap<String, u64>,
    refused_strangers: u64,
}

#[derive(Debug, Serialize)]
struct FoldFailureStatus {
    device: String,
    seq: u64,
    at: u64,
    class: String,
    reason: String,
}

impl From<&eprfs_peer::ChannelCounters> for ChannelStatus {
    fn from(counters: &eprfs_peer::ChannelCounters) -> Self {
        let last_fold_failure =
            counters
                .last_fold_failure_parts()
                .map(|(device, seq, at, class, reason)| FoldFailureStatus {
                    device: device.to_string(),
                    seq,
                    at,
                    class: class.to_string(),
                    reason: reason.to_string(),
                });
        Self {
            projection_failures: counters.projection_failures,
            last_projection_error: counters.last_projection_error.clone(),
            fold_failures: counters.fold_failures,
            fold_failures_ours: counters.fold_failures_ours,
            fold_failures_invalid: counters.fold_failures_invalid,
            last_fold_failure,
            oversized_events: counters.oversized_events,
            over_budget_folds: counters.over_budget_folds,
            refused_connections: counters.refused_connections.clone(),
            refused_strangers: counters.refused_strangers,
        }
    }
}

const MAX_CURRENT_CROSSING_DROP_ROWS: usize = 5;

/// Receiver-side crossing refusals under the current rules and bounded older-rule summaries.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct CrossingDropStatus {
    current: Vec<CrossingDropRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    overflow: Option<CrossingDropOverflowStatus>,
    history: Vec<CrossingDropHistory>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    evicted: Vec<EvictedCrossingDropHistory>,
    #[serde(skip)]
    current_more: usize,
}

impl CrossingDropStatus {
    fn is_empty(&self) -> bool {
        self.current.is_empty()
            && self.overflow.is_none()
            && self.history.is_empty()
            && self.evicted.is_empty()
    }
}

/// One persisted receiver-side crossing refusal as `status --json` reports it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CrossingDropRow {
    device: String,
    measure: String,
    kind: String,
    count: u64,
    first_seen: u64,
    last_seen: u64,
}

/// The aggregate beyond the persisted row bound for the current rules digest.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CrossingDropOverflowStatus {
    count: u64,
    first_seen: u64,
    last_seen: u64,
}

/// One older rules generation as `status --json` reports it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CrossingDropHistory {
    rules: String,
    count: u64,
    last_seen: u64,
}

/// Refusals retained after their rules-digest groups were evicted.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct EvictedCrossingDropHistory {
    device: String,
    count: u64,
    last_seen: u64,
}

fn crossing_drop_status(table: &HeadTable) -> CrossingDropStatus {
    let current_rules = table.rules.as_ref().map(|state| state.digest.as_str());
    let mut current: Vec<_> = current_rules
        .into_iter()
        .flat_map(|rules| table.crossing_drop_entries(rules))
        .filter(|(_, _, _, drop)| drop.count > 0)
        .map(|(device, measure, kind, drop)| CrossingDropRow {
            device: device.to_owned(),
            measure: measure.to_owned(),
            kind: kind.to_owned(),
            count: drop.count,
            first_seen: drop.first_seen,
            last_seen: drop.last_seen,
        })
        .collect();
    let current_more = current.len().saturating_sub(MAX_CURRENT_CROSSING_DROP_ROWS);
    current.truncate(MAX_CURRENT_CROSSING_DROP_ROWS);
    let overflow = current_rules
        .and_then(|rules| table.crossing_drop_overflow(rules))
        .filter(|overflow| overflow.count > 0)
        .map(|overflow| CrossingDropOverflowStatus {
            count: overflow.count,
            first_seen: overflow.first_seen,
            last_seen: overflow.last_seen,
        });

    let mut history: Vec<_> = table
        .crossing_drop_rule_groups()
        .filter(|(rules, _)| Some(*rules) != current_rules)
        .filter_map(|(rules, rows)| {
            let (mut count, mut last_seen) = crossing_drop_summary(rows);
            if let Some(overflow) = table.crossing_drop_overflow(rules) {
                count = count.saturating_add(overflow.count);
                last_seen = last_seen.max(overflow.last_seen);
            }
            (count > 0).then(|| CrossingDropHistory {
                rules: rules.to_owned(),
                count,
                last_seen,
            })
        })
        .collect();
    history.sort_by(|a, b| {
        b.last_seen
            .cmp(&a.last_seen)
            .then_with(|| a.rules.cmp(&b.rules))
    });
    let evicted = table
        .evicted_crossing_drop_totals()
        .filter(|(_, total)| total.count > 0)
        .map(|(device, total)| EvictedCrossingDropHistory {
            device: device.to_owned(),
            count: total.count,
            last_seen: total.last_seen,
        })
        .collect();
    CrossingDropStatus {
        current,
        overflow,
        history,
        evicted,
        current_more,
    }
}

fn crossing_drop_summary(rows: &eprfs_peer::CrossingDrops) -> (u64, u64) {
    rows.values()
        .flat_map(std::collections::BTreeMap::values)
        .flat_map(std::collections::BTreeMap::values)
        .fold((0u64, 0u64), |(count, latest), drop| {
            (count.saturating_add(drop.count), latest.max(drop.last_seen))
        })
}

fn crossing_drop_line(drop: &CrossingDropRow) -> String {
    format!(
        "dropped {} events of kind {}/{} from {}: not in this device's crosses",
        drop.count,
        drop.measure,
        drop.kind,
        short(&drop.device)
    )
}

fn crossing_drop_overflow_line(overflow: &CrossingDropOverflowStatus) -> String {
    format!(
        "dropped {} additional events beyond the {} persisted crossing-drop rows for these rules",
        overflow.count,
        eprfs_peer::MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP
    )
}

fn crossing_drop_history_line(history: &CrossingDropHistory) -> String {
    let last_seen = i64::try_from(history.last_seen)
        .ok()
        .and_then(chrono::DateTime::<chrono::Utc>::from_timestamp_millis)
        .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_else(|| format!("{}ms", history.last_seen));
    let short_rules = history.rules.get(..8).unwrap_or(&history.rules);
    format!(
        "{} events dropped before {last_seen} under rules {short_rules}",
        history.count
    )
}

fn evicted_crossing_drop_history_line(history: &EvictedCrossingDropHistory) -> String {
    format!(
        "{} earlier events from {} under evicted rules",
        history.count,
        short(&history.device)
    )
}

fn crossing_drop_more_line(more: usize) -> Option<String> {
    (more > 0).then(|| format!("… and {more} more"))
}

/// One node id's refused connections, as `status` reports them.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RefusedConnections {
    node_id: String,
    device: Option<String>,
    count: u64,
}

/// The daemon's loaded rules and whether the policy file is ready to replace them.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RulesStatus {
    digest: String,
    short: String,
    state: String,
    policy: PathBuf,
    reason: Option<String>,
    /// Whether the policy file on disk splits this device's event list; `None` when it does not
    /// read. The status schema does not hold it.
    #[serde(skip)]
    event_parts: Option<bool>,
}

fn rules_status(loaded: Option<&RulesState>) -> Option<RulesStatus> {
    let loaded = loaded?;
    let mut status = RulesStatus {
        digest: loaded.digest.to_string(),
        short: loaded.digest.short().to_string(),
        state: "loaded".into(),
        policy: loaded.policy.clone(),
        reason: None,
        event_parts: None,
    };
    let on_disk = Rules::from_policy_file(
        &loaded.policy,
        &crate::flow::station_crossing::shape_registry(),
    );
    status.event_parts = on_disk.as_ref().ok().map(Rules::event_parts);
    if let Some(reason) = &loaded.pending {
        status.state = "reloading".into();
        status.reason = Some(reason.clone());
        return Some(status);
    }
    match on_disk {
        Ok(on_disk) if on_disk.digest().as_str() == loaded.digest.as_str() => {}
        Ok(on_disk) => {
            status.state = "reloading".into();
            status.reason = Some(format!(
                "policy digest {} differs from loaded {}",
                on_disk.digest().short(),
                loaded.digest.short()
            ));
        }
        Err(error) => {
            status.state = "reloading".into();
            status.reason = Some(format!("policy cannot be read: {error}"));
        }
    }
    Some(status)
}

fn status(options: &Options) -> PeerResult<ExitCode> {
    let device = Device::open(&options.root, options.handle.as_deref())?;
    let admission = device.admission()?;
    let table = HeadTable::load(&device.peer_dir)?;
    let recovery = eprfs_peer::PeerRecoveryStatus::load(&device.peer_dir);
    let did = device.key.did_key();
    let now = unix_ms();
    let prefix = table
        .store
        .as_ref()
        .filter(|place| place.log.is_file())
        .and_then(|place| crate::flow::ledger_view::open_raw_for_crossing(&place.root).ok())
        .and_then(|store| store.records_with_offsets().ok());
    // Join the signed refusals against the same raw prefix used for fold coverage.
    // Never reopen the ledger for a refusal, or count a newer event than that prefix.
    let records = prefix.as_ref().map_or(&[][..], |p| p.records.as_slice());
    let mut sent: BTreeMap<_, _> = table
        .devices
        .iter()
        .filter(|(member, h)| {
            admission.admits_device(member) && (!h.nack.refused.is_empty() || h.nack.overflowed())
        })
        .map(|(member, h)| (member.as_str(), sent_drops(&h.nack, records)))
        .collect();
    let coverage_store = prefix.as_ref().map(halt::indexed);
    let admitted: Vec<&str> = admission.devices().into_iter().collect();
    let landing_halts = coverage_store.as_ref().map_or(0, |log| {
        halt::standing(records, log, &table, &admitted).len()
    });
    let mut devices = Vec::new();
    let mut node_id = None;
    for node in admission.nodes() {
        let Some(member) = admission.admits(&node) else {
            continue;
        };
        if member == did {
            node_id = Some(node.to_string());
            continue;
        }
        let head = table.devices.get(member);
        let recovered = recovery.devices.get(member);
        devices.push(DeviceStatus {
            device: member.to_string(),
            node_id: node.to_string(),
            seq: head.map(|h| h.seq),
            root: head.map(|h| h.root.to_string()),
            age_s: head.map(|h| now.saturating_sub(h.folded_at) / 1000),
            heard_age_s: recovered
                .and_then(|state| state.last_heard_at)
                .map(|at| now.saturating_sub(at) / 1000),
            folded_age_s: head.map(|h| now.saturating_sub(h.folded_at) / 1000),
            probe_ok: recovered.and_then(|state| state.last_probe.map(|probe| probe.ok)),
            probe_unsupported: recovered
                .and_then(|state| state.last_probe.map(|probe| probe.unsupported)),
            probe_age_s: recovered.and_then(|state| {
                state
                    .last_probe
                    .map(|probe| now.saturating_sub(probe.at) / 1000)
            }),
            resubscriptions: recovered.map_or(0, |state| state.resubscriptions),
            connection_resets: recovered.map_or(0, |state| state.connection_resets),
            events_folded: head.map_or(0, |h| h.events_folded),
            sent_drops: sent.remove(member),
            acked: head.and_then(|h| h.folded.get(&did).copied()),
            coverage: head.map(|head| {
                coverage_store
                    .as_ref()
                    .map_or(FoldCoverageState::Legacy, |store| {
                        store.fold_coverage(member, head)
                    })
            }),
            event_list: table.channel.event_lists.get(member).copied(),
        });
    }
    let rows = roster_rows_from_file(&device.lineage.roster)?;
    let refused_connections = table
        .channel
        .refused_connections
        .iter()
        .map(|(node, count)| RefusedConnections {
            node_id: node.clone(),
            device: rows.iter().find_map(|row| match row {
                ParticipantRow::PeerEndpoint {
                    device, node_id, ..
                } if node_id == node => Some(device.clone()),
                _ => None,
            }),
            count: *count,
        })
        .collect();
    let refused_strangers = table.channel.refused_strangers;
    let cli_cid = std::env::current_exe()
        .ok()
        .and_then(|path| crate::bin::daemon_store().ok()?.executable_cid(&path).ok());
    let daemon_cids: Vec<_> = crate::bin::daemon_store()?
        .live_daemons(&crate::bin::daemon_proc_root())?
        .into_iter()
        .map(|pin| pin.running_cid.unwrap_or(pin.cid))
        .collect();
    let daemon_differs = daemon_cids.iter().any(|cid| Some(cid) != cli_cid.as_ref());
    // Read against the daemon's recorded store and policy file, never this checkout's: a store
    // or policy that cannot be read is reported by the lines above, not here.
    let (withheld, missing_shapes) = match (&table.store, &table.rules) {
        (Some(place), Some(state)) if place.log.is_file() => {
            match CrossingAllowList::from_policy_file(
                &state.policy,
                &crate::flow::station_crossing::shape_registry(),
            ) {
                Ok(allow) => (
                    withheld_crossings(&place.root, &allow).unwrap_or_default(),
                    missing_shape_lines(&allow),
                ),
                Err(_) => (Vec::new(), Vec::new()),
            }
        }
        _ => (Vec::new(), Vec::new()),
    };
    let station_records_uncrossed = table
        .store
        .as_ref()
        .filter(|place| place.log.is_file())
        .and_then(|place| {
            crate::flow::station_crossing::repair_at(
                &place.root,
                &did,
                crate::flow::station_crossing::Mode::Check,
            )
            .ok()
        })
        .map(|repair| repair.missing);
    let artifact_gate = table
        .store
        .as_ref()
        .filter(|place| place.log.is_file())
        .and_then(|place| crate::flow::ledger_view::LocalFlowStore::open(&place.root).ok())
        .and_then(|store| store.events().ok())
        .map(|events| {
            eprfs_peer::artifact_gate_counts(
                events.iter().map(|(_, event)| event),
                &did,
                SystemTime::now(),
            )
        });
    let follow_outcomes = follow_status::follow_outcomes(&crate::bin::daemon_proc_root());
    let crossing_drops = crossing_drop_status(&table);
    let channel = ChannelStatus::from(&table.channel);
    let event_list = table.channel.event_lists.get(&did).copied();
    let outcome = StatusOutcome {
        event_list,
        follow_outcomes,
        artifact_gate,
        withheld_crossings: withheld,
        missing_shapes,
        station_records_uncrossed,
        cli_cid,
        daemon_cids,
        daemon_differs,
        refused_strangers,
        handle: device.lineage.handle.clone(),
        chain_root: device.lineage.chain_root.clone(),
        device: did,
        node_id,
        own_seq: table.own.as_ref().map(|own| own.seq),
        rules: rules_status(table.rules.as_ref()),
        devices,
        dropped: table.dropped,
        crossing_drops,
        channel,
        refused_connections,
        landing_halts,
    };
    if options.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        render(&outcome);
    }
    Ok(ExitCode::SUCCESS)
}

fn render(outcome: &StatusOutcome) {
    println!(
        "CLI CID: {}",
        outcome.cli_cid.as_deref().unwrap_or("unknown")
    );
    println!(
        "peer daemon CID: {}{}",
        if outcome.daemon_cids.is_empty() {
            "no daemon running".into()
        } else {
            outcome.daemon_cids.join(", ")
        },
        if outcome.daemon_differs {
            " (differs from this CLI)"
        } else {
            ""
        }
    );
    println!(
        "this device  {}  head seq {}  ({}'s devices)",
        short(&outcome.device),
        outcome
            .own_seq
            .map_or_else(|| "none yet".to_string(), |seq| seq.to_string()),
        outcome.handle
    );
    if outcome.landing_halts > 0 {
        println!(
            "peer landing HALTED: {} stop(s) stand; `epr flow halts` names each",
            outcome.landing_halts
        );
    }
    let now = unix_ms();
    let stopped = outcome.channel.last_projection_error.is_some();
    for line in event_list_lines(&outcome.device, outcome.event_list.as_ref(), stopped, now) {
        println!("{line}");
    }
    match &outcome.rules {
        Some(rules) if rules.state == "loaded" => {
            println!("rules: {} ({})", rules.short, rules.policy.display())
        }
        Some(rules) => println!(
            "rules: reloading — {}",
            rules.reason.as_deref().unwrap_or("policy changed")
        ),
        None => println!("rules: unknown — no daemon has recorded the rules it loaded"),
    }
    if let Some(rules) = &outcome.rules {
        if let Some(parts) = rules.event_parts {
            println!(
                "event list parts: {} in that policy file",
                if parts { "on" } else { "off" }
            );
        }
        for line in withheld_lines(&outcome.withheld_crossings, &rules.policy) {
            println!("{line}");
        }
    }
    for line in &outcome.missing_shapes {
        println!("{line}");
    }
    if let Some(uncrossed) = outcome.station_records_uncrossed.filter(|n| *n > 0) {
        println!(
            "station records without a crossing event: {uncrossed} — `epr flow station cross \
             --repair` on the served checkout"
        );
    }
    if let Some(gate) = &outcome.artifact_gate {
        println!(
            "artifact gate since {}  served by reach {}  by method row {}  slotless records {}",
            gate.since, gate.reach_draws, gate.row_draws, gate.slotless_designated
        );
    }
    for line in follow_status::follow_lines(&outcome.follow_outcomes) {
        println!("{line}");
    }
    if outcome.devices.is_empty() {
        println!("no other device is admitted on this roster");
    }
    for device in &outcome.devices {
        match (device.seq, &device.root, device.folded_age_s) {
            (Some(seq), Some(root), Some(folded_age)) => println!(
                "device  {}  head seq {seq}  root {}  HEARD {}  FOLDED {folded_age}s ago  {} \
                 events folded  acks ours to seq {}",
                short(&device.device),
                short(root),
                device
                    .heard_age_s
                    .map_or_else(|| "unknown".to_string(), |age| format!("{age}s ago")),
                device.events_folded,
                device
                    .acked
                    .map_or_else(|| "none".to_string(), |seq| seq.to_string())
            ),
            _ => println!("device  {}  no head folded yet", short(&device.device)),
        }
        let probe = match (
            device.probe_ok,
            device.probe_unsupported,
            device.probe_age_s,
        ) {
            (Some(true), Some(true), Some(age)) => {
                format!("unsupported (older peer) {age}s ago")
            }
            (Some(true), _, Some(age)) => format!("ok {age}s ago"),
            (Some(false), _, Some(age)) => format!("fail {age}s ago"),
            _ => "none".to_string(),
        };
        println!(
            "{}: probe {probe}  resubscribes {}  reset attempts {}",
            short(&device.device),
            device.resubscriptions,
            device.connection_resets
        );
        if let Some(drops) = &device.sent_drops {
            for row in &drops.kinds {
                println!(
                    "{} dropped {} events of kind {}/{} from this device",
                    device.device, row.events, row.measure, row.kind
                );
            }
            if drops.unmatched > 0 || drops.truncated {
                println!(
                    "{} refusal list: {} unmatched, truncated={}",
                    device.device, drops.unmatched, drops.truncated
                );
            }
        }
        if let Some(line) = fold_coverage_line(device) {
            println!("{line}");
        }
        if device.seq.is_some() {
            for line in event_list_lines(&device.device, device.event_list.as_ref(), false, now) {
                println!("{line}");
            }
        }
    }
    let d = outcome.dropped;
    println!(
        "dropped heads  unadmitted {}  forged {}  rollback {}  replayed {}  malformed {}",
        d.unadmitted, d.forged, d.rollback, d.replayed, d.malformed
    );
    for drop in &outcome.crossing_drops.current {
        println!("{}", crossing_drop_line(drop));
    }
    if let Some(line) = crossing_drop_more_line(outcome.crossing_drops.current_more) {
        println!("{line}");
    }
    if let Some(overflow) = &outcome.crossing_drops.overflow {
        println!("{}", crossing_drop_overflow_line(overflow));
    }
    for history in &outcome.crossing_drops.history {
        println!("{}", crossing_drop_history_line(history));
    }
    for history in &outcome.crossing_drops.evicted {
        println!("{}", evicted_crossing_drop_history_line(history));
    }
    if !outcome.refused_connections.is_empty() || outcome.refused_strangers > 0 {
        let mut refused: Vec<String> = outcome
            .refused_connections
            .iter()
            .map(|r| {
                let who = r
                    .device
                    .as_deref()
                    .map_or_else(|| format!("stranger {}", short(&r.node_id)), short);
                format!("{who}: {}", r.count)
            })
            .collect();
        if outcome.refused_strangers > 0 {
            refused.push(format!("strangers: {}", outcome.refused_strangers));
        }
        println!("refused connections  {}", refused.join("  "));
    }
    let c = &outcome.channel;
    if let Some(error) = &c.last_projection_error {
        println!(
            "channel NOT PROJECTING ({} failures): {error} — nothing new of this device crosses",
            c.projection_failures
        );
    }
    if let Some(line) = folds_line(c, now) {
        println!("{line}");
    }
}

/// How full `device`'s event list is and, when it is filling, what to do. `stopped` says this
/// device's channel is not projecting, so a size that fits may be older than the list is.
fn event_list_lines(
    device: &str,
    list: Option<&eprfs_peer::EventList>,
    stopped: bool,
    now_ms: u64,
) -> Vec<String> {
    let device = short(device);
    let Some(list) = list else {
        return vec![format!(
            "{device}: event list not measured yet; this device's peer daemon does it at the next \
             new record of that device"
        )];
    };
    let mut line = format!("{device}: {}", list.line(now_ms));
    if stopped && !list.is_full() {
        line.push_str(" (the channel is not projecting, so the list may be larger now)");
    }
    let mut lines = vec![line];
    if let Some(advice) = list.advice() {
        lines.push(format!("WARN {device}: {advice}"));
    }
    lines
}

fn folds_line(counters: &ChannelStatus, now_ms: u64) -> Option<String> {
    if counters.fold_failures + counters.oversized_events + counters.over_budget_folds == 0 {
        return None;
    }
    let failure = counters.last_fold_failure.as_ref().map_or_else(
        || {
            format!(
                " (ours {}, invalid {})",
                counters.fold_failures_ours, counters.fold_failures_invalid
            )
        },
        |failure| {
            let age_s = now_ms.saturating_sub(failure.at) / 1_000;
            format!(
                " (ours {}, invalid {}; last: {} seq {}, {}s ago, {}: {})",
                counters.fold_failures_ours,
                counters.fold_failures_invalid,
                short(&failure.device),
                failure.seq,
                age_s,
                failure.class,
                failure.reason
            )
        },
    );
    Some(format!(
        "folds  failed {}{}  oversized events {}  over budget {}",
        counters.fold_failures, failure, counters.oversized_events, counters.over_budget_folds
    ))
}

fn fold_coverage_line(device: &DeviceStatus) -> Option<String> {
    match (device.seq, device.coverage) {
        (Some(seq), Some(FoldCoverageState::Incomplete)) => Some(format!(
            "{}: events beyond head {seq} not counted: fold incomplete",
            short(&device.device)
        )),
        (Some(_), Some(FoldCoverageState::Legacy)) => Some(format!(
            "{}: fold coverage unavailable; sibling events use legacy unbounded replay",
            short(&device.device)
        )),
        (
            Some(_),
            Some(FoldCoverageState::Inapplicable {
                record_count,
                covered,
            }),
        ) => Some(format!(
            "{}: coverage does not apply (record count {record_count} != covered {covered} below \
             offset; duplicate or rewritten records): full replay",
            short(&device.device)
        )),
        _ => None,
    }
}

/// `epr peer leases`: the steward lease view for this device, now.
///
/// It reads the channel store `epr peer serve` recorded in the head table (the checkout at
/// `--root` only when no daemon has served on this device yet), never creating one: a recorded
/// store that is gone is an error. The output says how this workspace stands first: `device`
/// (with the view), `not_a_device` (no device key, not on a roster here, or no endpoint row: its
/// steward-scoped resources are container-scoped) or `revoked` (its binding is contested). It
/// exits non-zero only when the view could not be computed.
fn leases(options: &Options) -> PeerResult<ExitCode> {
    let table = HeadTable::load(&peer_dir()?)?;
    let root = table
        .store
        .as_ref()
        .map_or_else(|| options.root.clone(), |place| place.root.clone());
    let policy = options.policy.clone().unwrap_or_else(|| {
        table.rules.as_ref().map_or_else(
            || options.root.join(POLICY_REL),
            |state| state.policy.clone(),
        )
    });
    let scope = StewardScope::from_policy_file(&policy)?;
    // A recorded channel store that is gone is never read as an empty (free) one.
    if let Some(place) = table.store.as_ref().filter(|place| !place.log.is_file()) {
        return Err(PeerCliError::InvalidArguments(format!(
            "the channel store `{}` that epr peer serve recorded is gone; restart epr peer serve \
             on this device's checkout",
            place.log.display()
        )));
    }
    let now = unix_ms();
    let settlement = scope.settlement();
    let mut out = serde_json::Map::new();
    out.insert(
        "rules".into(),
        serde_json::to_value(rules_status(table.rules.as_ref()))?,
    );
    out.insert("now".into(), now.into());
    out.insert("confirm_wait_s".into(), settlement.confirm_wait_s.into());
    out.insert("fence_margin_s".into(), settlement.fence_margin_s.into());
    out.insert("max_skew_s".into(), settlement.max_skew_s.into());
    let standing = match standing(&root, options.handle.as_deref())? {
        Standing::Device(device) => device,
        Standing::NotADevice(why) => {
            return answer(options, out, "not_a_device", None, &why);
        }
        Standing::Revoked(did) => {
            return answer(
                options,
                out,
                "revoked",
                Some(did),
                "this device's binding is contested",
            );
        }
    };
    let (device, admission) = *standing;
    let did = device.key.did_key();
    if !admission.admits_device(&did) {
        return answer(
            options,
            out,
            "not_a_device",
            Some(did),
            "no PeerEndpoint row names this device's peer (run: epr actor device endpoint)",
        );
    }
    let log = crate::flow::plane::flows_path(&root)?;
    if !log.is_file() {
        return Err(PeerCliError::InvalidArguments(format!(
            "this checkout has no flow store at `{}`; nothing of this device's channel is here",
            log.display()
        )));
    }
    let store = crate::flow::ledger_view::open_raw_for_crossing(&root)
        .map_err(|e| PeerCliError::Peer(PeerError::FlowStore(e)))?;
    let mut code = ExitCode::SUCCESS;
    let events = if options.rebuild {
        let (events, found) = rebuild_lease_events(&store)?;
        if found == LeaseRebuild::Differ {
            code = ExitCode::from(LEASE_REBUILD_DIFFERS);
        }
        let found = rebuild_line(&found);
        eprintln!("kept lease store: {found}");
        out.insert("rebuild".into(), found.into());
        events
    } else {
        lease_events(&store)?
    };
    let policy = lane::policy(&root, &device, &admission, now, settlement)?;
    let mut view = eprfs_peer::lease_view_with_presence(
        &did,
        &events,
        &table,
        &admission,
        now,
        settlement,
        policy.as_ref(),
    )?;
    if let Some(policy) = policy {
        let incomplete: Vec<_> = table
            .devices
            .iter()
            .filter_map(|(other, head)| {
                (admission.admits_device(other) && head.nack.lease_incomplete()).then_some(other)
            })
            .collect();
        out.insert("laneIncomplete".into(), serde_json::to_value(incomplete)?);
        out.insert("lanePresence".into(), serde_json::to_value(policy)?);
    }
    // The other devices as this one has folded them (berth status lists their moorings beside
    // the leases above), replayed in each device's own order, as the leases are.
    let others = other_devices(&did, &events, &table, &admission)?;
    view.retain(|resource, _| scope.covers(resource));
    let seen: serde_json::Map<String, serde_json::Value> = table
        .devices
        .iter()
        .filter(|(other, _)| admission.admits_device(other))
        .map(|(other, head)| (other.clone(), head.seq.into()))
        .collect();
    out.insert("standing".into(), "device".into());
    out.insert("device".into(), did.into());
    // The device store the view was read from, which berth remembers as where steward records
    // are written and where its inbox is scanned: from a linked worktree, the main checkout.
    let store = crate::flow::plane::store_root(&root)?;
    out.insert(
        "store".into(),
        std::fs::canonicalize(&store)
            .unwrap_or(store)
            .display()
            .to_string()
            .into(),
    );
    out.insert("seen".into(), seen.into());
    out.insert("others".into(), serde_json::to_value(others)?);
    // Whether this device's own daemon runs: an unconfirmed claim with none names that cure.
    out.insert(
        "serving".into(),
        ServeLock::held(&device.peer_dir).map_or(serde_json::Value::Null, Into::into),
    );
    if options.json {
        for (resource, verdict) in view {
            out.insert(resource, serde_json::to_value(verdict)?);
        }
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(code);
    }
    if view.is_empty() {
        println!("no live lease on a steward-scoped resource");
    }
    for (resource, verdict) in &view {
        println!("{resource:<18} {}", lease_line(verdict, now));
    }
    Ok(code)
}

/// `epr peer leases --rebuild`: what was kept did not match the store.
const LEASE_REBUILD_DIFFERS: u8 = 6;

fn rebuild_line(found: &LeaseRebuild) -> String {
    match found {
        LeaseRebuild::Agree => "agree".to_string(),
        LeaseRebuild::Differ => {
            "differ: the kept file did not match the flow store; the answer below is read from the \
             flow store. This is a defect, or somebody changed the kept file"
                .to_string()
        }
        LeaseRebuild::NoKeptFile => "no kept file".to_string(),
        LeaseRebuild::NotUsable(why) => format!("kept file not usable: {why}"),
    }
}

fn wait_detail(
    device: &str,
    needs_seq: Option<u64>,
    acked_seq: Option<u64>,
    head_seq: Option<u64>,
    processed_at: Option<u64>,
    now: u64,
) -> String {
    let device = short(device);
    let Some(needs_seq) = needs_seq else {
        return format!(
            "{device}: no own head has carried the claim yet (waiting on the next announce)"
        );
    };
    let acknowledged = acked_seq.map_or_else(
        || "has not acknowledged yet".to_string(),
        |acked| format!("it acknowledges {acked}"),
    );
    let head = match (head_seq, processed_at) {
        (Some(seq), Some(processed_at)) => format!(
            "its head seq {seq} processed {}s ago",
            now.saturating_sub(processed_at) / 1000
        ),
        (Some(seq), None) => format!("its head seq {seq} has no processing time"),
        (None, _) => "no head held here".to_string(),
    };
    format!("{device} to acknowledge our seq {needs_seq} ({acknowledged}; {head})")
}

fn lease_line(verdict: &LeaseVerdict, now: u64) -> String {
    match verdict {
        LeaseVerdict::Effective { session } => format!("effective, held by {session} here"),
        LeaseVerdict::Pending {
            session,
            waiting_on,
            waiting,
        } => {
            let line = format!(
                "pending for {session} here, waiting on {}",
                waiting_on
                    .iter()
                    .map(|device| short(device))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            let detail = waiting
                .iter()
                .map(|wait| {
                    wait_detail(
                        &wait.device,
                        wait.needs_seq,
                        wait.acked_seq,
                        wait.head_seq,
                        wait.processed_at,
                        now,
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            if detail.is_empty() {
                line
            } else {
                format!("{line} — {detail}")
            }
        }
        // berth formats the refusal line and its age; this line only names the device.
        LeaseVerdict::Unconfirmed {
            session,
            device,
            fenced,
            waiting,
            ..
        } => {
            let line = format!("unconfirmed for {session} here: {}", short(device));
            if *fenced {
                line
            } else if let Some(wait) = waiting {
                format!(
                    "{line} — {}",
                    wait_detail(
                        &wait.device,
                        wait.needs_seq,
                        wait.acked_seq,
                        wait.head_seq,
                        wait.processed_at,
                        now
                    )
                )
            } else {
                line
            }
        }
        LeaseVerdict::RefusedBy { session, device } => {
            format!("refused for {session} here by {}", short(device))
        }
        LeaseVerdict::HeldBy {
            device,
            session,
            overriding,
            ..
        } => format!(
            "held by {}/{session}{}",
            short(device),
            if *overriding {
                " (an override of this device's silence)"
            } else {
                ""
            }
        ),
    }
}

#[cfg(test)]
mod lease_line_tests {
    use super::*;
    use eprfs_peer::LeaseWait;

    fn waiting(needs_seq: Option<u64>) -> LeaseWait {
        LeaseWait {
            device: "sibling".into(),
            needs_seq,
            acked_seq: Some(4),
            head_seq: Some(11),
            processed_at: Some(1_000),
        }
    }

    #[test]
    fn pending_and_unconfirmed_lines_append_what_the_sibling_must_acknowledge() {
        let pending = LeaseVerdict::Pending {
            session: "codex-1".into(),
            waiting_on: vec!["sibling".into()],
            waiting: vec![waiting(Some(7))],
        };
        assert_eq!(
            lease_line(&pending, 6_000),
            "pending for codex-1 here, waiting on sibling — sibling to acknowledge our seq 7 \
             (it acknowledges 4; its head seq 11 processed 5s ago)"
        );

        let unconfirmed = LeaseVerdict::Unconfirmed {
            session: "codex-1".into(),
            device: "sibling".into(),
            last_seen: Some(1_000),
            fenced: false,
            override_at: None,
            waiting: Some(waiting(Some(7))),
        };
        assert_eq!(
            lease_line(&unconfirmed, 6_000),
            "unconfirmed for codex-1 here: sibling — sibling to acknowledge our seq 7 \
             (it acknowledges 4; its head seq 11 processed 5s ago)"
        );
    }

    #[test]
    fn a_wait_without_a_carrying_head_names_the_next_announce() {
        let pending = LeaseVerdict::Pending {
            session: "codex-1".into(),
            waiting_on: vec!["sibling".into()],
            waiting: vec![waiting(None)],
        };
        assert_eq!(
            lease_line(&pending, 6_000),
            "pending for codex-1 here, waiting on sibling — sibling: no own head has carried the \
             claim yet (waiting on the next announce)"
        );
    }
}

/// One completed gate verdict folded from an admitted sibling device.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GateVerdict {
    #[serde(skip_serializing_if = "Option::is_none")]
    host_class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    consumer_class: Option<String>,
    pub(crate) device: String,
    project: String,
    closure: String,
    pub(crate) commit: String,
    pub(crate) success: bool,
    pub(crate) seconds: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    attestation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
    /// The judged commit's author date. Kept as `at` for existing consumers; it is history order,
    /// not the gate run's wall-clock observation time.
    at: String,
    /// The gate run's wall-clock observation time. `None` is a legacy verdict and serializes as
    /// null so freshness readers cannot mistake the historical `at` for a run time.
    observed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    head_seq: Option<u64>,
    /// A typed gate Produce's derivation, verified offline from the record
    /// ([`verdict_derivation::judge`]). Absent for a legacy verdict and for a refused one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) derivation: Option<Box<verdict_derivation::VerifiedDerivation>>,
    /// Why a typed record's derivation was refused (`<cause>[: detail]`). The row stays, so the
    /// caller can name the cause; it is never a verified derivation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) derivation_refused: Option<String>,
    /// A carried measurement's signed grant, when the signature holds and the signed grant is this
    /// row's ([`verdict_derivation::judge_under_grant`]). Evidence only: no reuse or admission
    /// decision reads it, and `derivation` stays absent for such a row.
    #[serde(skip_serializing_if = "Option::is_none")]
    under_grant: Option<verdict_derivation::UnderGrant>,
    /// Why a measure's row shows no signed grant (`<cause>[: detail]`).
    #[serde(skip_serializing_if = "Option::is_none")]
    under_grant_refused: Option<String>,
    /// Whose key signed the verified derivation, by this device's roster alone ([`read_signers`]).
    /// Apart from `derivation`, which the record proves by itself; its `signerBinding` compares
    /// the key with `device`, whose channel the record came from. Absent without a verified
    /// derivation, because then no signer is proven.
    #[serde(skip_serializing_if = "Option::is_none")]
    signer_read: Option<SignerReading>,
    /// The brit build note the row carries, verified offline from the record
    /// ([`signed_build::judge`]), with its own `signerRead`. Evidence only: no reuse decision reads
    /// it, and `admit-update` reads it only to keep counting a red whose note does not vouch for its
    /// row. Absent for a row without one and for a refused one.
    #[serde(skip_serializing_if = "Option::is_none")]
    signed_build: Option<Box<signed_build::SignedBuild>>,
    /// Why the row's build note was refused (`<cause>[: detail]`; `held: …` for a note this reader
    /// does not know). The row stays, as for `derivation_refused`.
    #[serde(skip_serializing_if = "Option::is_none")]
    signed_build_refused: Option<String>,
}

/// A `signerRead` in words, for a row folded from device `via`.
fn signer_line(reading: &SignerReading, via: &str) -> String {
    match reading {
        SignerReading::OneDevice { device, .. } if device != via => {
            format!("one device {} (NOT this row's device)", short(device))
        }
        SignerReading::OneDevice { device, .. } => format!("one device {}", short(device)),
        SignerReading::Contested { devices, row_cids } => format!(
            "contested by {} roster rows naming {}",
            row_cids.len(),
            devices
                .iter()
                .map(|device| short(device))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        SignerReading::UnboundSigner => "unbound-signer".into(),
    }
}

fn one_slot<'a>(event: &'a FlowEvent, prefix: &str) -> Option<&'a str> {
    let mut values = slots(event).filter_map(|slot| slot.strip_prefix(prefix));
    let value = values.next()?;
    values.next().is_none().then_some(value)
}

/// Text another device wrote, fit for one terminal line: every character but printable ASCII is
/// written as its `\u{..}` escape, so no slot or note can start a line of its own, move the cursor
/// or reorder what is shown.
fn printable(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for c in text.chars() {
        if c == ' ' || c.is_ascii_graphic() {
            shown.push(c);
        } else {
            shown.extend(c.escape_unicode());
        }
    }
    shown
}

/// How many characters of another device's free text one field of a verdict row keeps. A refusal
/// cause that names two keys, or a key and a commit, fits.
const ROW_TEXT_LIMIT: usize = 240;

/// Free text another device wrote, cut on a character to [`ROW_TEXT_LIMIT`]. A row's text would
/// otherwise grow the whole answer past what its reader takes in, and hide a red among the rows. A
/// cut value ends in `...`, so it matches nothing; the row stays, whatever its text.
fn bounded(text: &str) -> String {
    if text.chars().nth(ROW_TEXT_LIMIT).is_none() {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(ROW_TEXT_LIMIT - 3).collect();
    cut.push_str("...");
    cut
}

/// A time slot another device wrote, for the text line: shown only when it is an RFC 3339 time.
/// [`printable`] alone is not enough there, because plain words can imitate the findings this
/// reader prints after it. The JSON row keeps the slot as written.
fn shown_time(slot: &str) -> String {
    if slot.is_empty() {
        "unknown".into()
    } else if DateTime::parse_from_rfc3339(slot).is_ok() {
        printable(slot)
    } else {
        "unreadable".into()
    }
}

pub(crate) mod gate_class;

fn verdict_from_event(
    event: &FlowEvent,
    me: &str,
    project: &str,
    closure: &str,
    admission: &Admission,
    heads: &HeadTable,
) -> Option<GateVerdict> {
    let device = one_slot(event, eprfs_peer::VIA_SLOT)?;
    if device == me || !admission.admits_device(device) {
        return None;
    }
    if one_slot(event, MEASURE_SLOT)? != GATE_VERDICT_MEASURE
        || one_slot(event, KIND_SLOT)? != "verdict"
    {
        return None;
    }
    // Exactly one of each, as for custody records: a duplicate never lets a later value stand.
    let once = |name: &str| one_slot(event, &format!("env:{name}="));
    if once("project")? != project || once("closure")? != closure {
        return None;
    }
    let success = match once("success")? {
        "true" => true,
        "false" => false,
        _ => return None,
    };
    let seconds = once("seconds")?.parse::<f64>().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let (derivation, derivation_refused) = match verdict_derivation::judge(event, device) {
        verdict_derivation::DerivationClaim::None => (None, None),
        verdict_derivation::DerivationClaim::Verified(verified) => (Some(verified), None),
        verdict_derivation::DerivationClaim::Refused(cause) => (None, Some(cause)),
    };
    let (under_grant, under_grant_refused) =
        match verdict_derivation::judge_under_grant(event, device) {
            None => (None, None),
            Some(Ok(verified)) => (Some(verified), None),
            Some(Err(cause)) => (None, Some(cause)),
        };
    let (signed_build, signed_build_refused) = match signed_build::judge(event, device) {
        signed_build::SignedBuildClaim::None => (None, None),
        signed_build::SignedBuildClaim::Verified(verified) => (Some(verified), None),
        signed_build::SignedBuildClaim::Refused(cause) => (None, Some(cause)),
    };
    Some(GateVerdict {
        host_class: once("hostClass").and_then(gate_class::reported),
        consumer_class: None,
        device: device.to_string(),
        project: project.to_string(),
        closure: closure.to_string(),
        commit: once("commit")
            .filter(|id| crate::flow::misses::is_full_object_id(id))?
            .to_string(),
        success,
        seconds,
        attestation_id: once("attestationId").map(bounded),
        agent_id: once("agentId").map(bounded),
        at: bounded(&event.occurred_at),
        observed_at: once("observedAt").map(bounded),
        head_seq: heads.devices.get(device).map(|head| head.seq),
        derivation,
        derivation_refused,
        under_grant,
        under_grant_refused,
        // Read by the caller, which holds the lineage.
        signer_read: None,
        signed_build,
        signed_build_refused,
    })
}

/// The gate verdicts for `project` and `closure` folded from admitted sibling devices into the
/// flow store this device's daemon serves (recorded in its head table, else `root`), in flow
/// order, each with the folded record it was read from. This device's own records and records
/// from a device the roster does not admit are never read. `epr peer verdicts` prints these rows;
/// `epr flow gate-use` draws on one of them, so both apply one admission rule.
///
/// # Errors
///
/// When this workspace is no admitted device of its steward, the recorded store is gone, or the
/// flow store cannot be read.
pub(crate) fn sibling_verdicts(
    root: &Path,
    handle: Option<&str>,
    project: &str,
    closure: &str,
) -> PeerResult<Vec<(FlowEvent, GateVerdict)>> {
    admitted_verdicts(root, handle, project, closure).map(|read| read.found)
}

/// What [`admitted_verdicts`] found, and the one reading of the roster it admitted by.
struct AdmittedVerdicts {
    found: Vec<(FlowEvent, GateVerdict)>,
    roster: Vec<ParticipantRow>,
    chain_root: String,
}

/// [`sibling_verdicts`], keeping the roster it was admitted by.
fn admitted_verdicts(
    root: &Path,
    handle: Option<&str>,
    project: &str,
    closure: &str,
) -> PeerResult<AdmittedVerdicts> {
    let table = HeadTable::load(&peer_dir()?)?;
    let root = table
        .store
        .as_ref()
        .map_or_else(|| root.to_path_buf(), |place| place.root.clone());
    if let Some(place) = table.store.as_ref().filter(|place| !place.log.is_file()) {
        return Err(PeerCliError::InvalidArguments(format!(
            "the channel store `{}` that epr peer serve recorded is gone; restart epr peer serve \
             on this device's checkout",
            place.log.display()
        )));
    }
    let (device, _) = match standing(&root, handle)? {
        Standing::Device(device) => *device,
        Standing::NotADevice(why) => return Err(PeerCliError::InvalidArguments(why)),
        Standing::Revoked(did) => {
            return Err(PeerCliError::InvalidArguments(format!(
                "{did} is revoked: this device's binding is contested"
            )))
        }
    };
    // Read once: who is admitted and whose key signed are answered by the same rows.
    let roster = roster_rows_from_file(&device.lineage.roster)?;
    let admission = Admission::from_roster(&roster, &device.lineage.chain_root, &verifier());
    let did = device.key.did_key();
    if !admission.admits_device(&did) {
        return Err(PeerCliError::InvalidArguments(
            "no PeerEndpoint row names this device's peer (run: epr actor device endpoint)".into(),
        ));
    }
    let log = crate::flow::plane::flows_path(&root)?;
    if !log.is_file() {
        return Err(PeerCliError::InvalidArguments(format!(
            "this checkout has no flow store at `{}`; nothing of this device's channel is here",
            log.display()
        )));
    }
    let store = crate::flow::ledger_view::LocalFlowStore::open(&root)
        .map_err(|e| PeerCliError::Peer(PeerError::FlowStore(e)))?;
    let found = store
        .events()
        .map_err(|e| PeerCliError::Peer(PeerError::FlowStore(e)))?
        .into_iter()
        .filter_map(|(_, event)| {
            verdict_from_event(&event, &did, project, closure, &admission, &table)
                .map(|row| (event, row))
        })
        .collect();
    Ok(AdmittedVerdicts {
        found,
        roster,
        chain_root: device.lineage.chain_root,
    })
}

/// Fills [`GateVerdict::signer_read`] on each row with a verified derivation, and
/// [`signed_build::SignedBuild::signer_read`] on each verified build note, by one reading of the
/// roster. Only `verdicts` prints them, so only `verdicts` pays for it.
fn read_row_signers(rows: &mut [GateVerdict], roster: &[ParticipantRow], chain_root: &str) {
    let signers: BTreeSet<String> = rows
        .iter()
        .flat_map(|row| {
            let derivation = row.derivation.as_ref().map(|note| &note.signer);
            derivation
                .into_iter()
                .chain(row.signed_build.as_ref().map(|note| &note.signer))
        })
        .filter_map(|signer| verdict_derivation::signer_did(signer))
        .collect();
    let asked = signers.iter().map(String::as_str).collect();
    let readings = read_signers(roster, chain_root, &asked, &verifier());
    let read = |signer: &str| {
        let reading =
            verdict_derivation::signer_did(signer).and_then(|did| readings.get(&did).cloned());
        Some(reading.unwrap_or(SignerReading::UnboundSigner))
    };
    for row in rows {
        if let Some(note) = &row.derivation {
            row.signer_read = read(&note.signer);
        }
        if let Some(note) = &mut row.signed_build {
            note.signer_read = read(&note.signer);
        }
    }
}

/// `epr peer verdicts`: matching verdicts folded from admitted devices other than this one.
fn verdicts(options: &Options) -> PeerResult<ExitCode> {
    let project = options
        .project
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            PeerCliError::InvalidArguments(format!("--project needs a value\n{}", usage()))
        })?;
    let closure = options
        .closure
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            PeerCliError::InvalidArguments(format!("--closure needs a value\n{}", usage()))
        })?;
    let read = admitted_verdicts(&options.root, options.handle.as_deref(), project, closure)?;
    let mut rows: Vec<GateVerdict> = read.found.into_iter().map(|(_, row)| row).collect();
    if rows
        .iter()
        .any(|row| row.derivation.is_some() || row.signed_build.is_some())
    {
        read_row_signers(&mut rows, &read.roster, &read.chain_root);
    }
    // Preserve the entire historical wire shape, even in a mixed response.
    if options.json && rows.iter().any(|row| row.host_class.is_some()) {
        let class = gate_class::local();
        for row in rows.iter_mut().filter(|row| row.host_class.is_some()) {
            row.consumer_class.clone_from(&class);
        }
    }
    if options.json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else if rows.is_empty() {
        println!("no sibling verdict for {project} closure {closure}");
    } else {
        for row in rows {
            let observed = row.observed_at.as_deref().unwrap_or_default();
            // A refusal cause may quote what another device wrote, so it prints as one quoted
            // string: no words in it can pass for a finding of this reader.
            let derivation = match (&row.derivation, &row.derivation_refused) {
                (Some(verified), _) => format!(
                    "  derivation verified ({}, output {})",
                    verified.signer_binding, verified.output
                ),
                (None, Some(cause)) => format!("  derivation refused: {cause:?}"),
                (None, None) => String::new(),
            };
            let under_grant = match (&row.under_grant, &row.under_grant_refused) {
                (Some(under), _) => format!("  measured under grant {}", under.grant),
                (None, Some(cause)) => format!("  grant refused: {cause:?}"),
                (None, None) => String::new(),
            };
            let signer = row
                .signer_read
                .as_ref()
                .map(|reading| format!("  signer: {}", signer_line(reading, &row.device)))
                .unwrap_or_default();
            let signed = match (&row.signed_build, &row.signed_build_refused) {
                (Some(signed), _) => format!(
                    "  signed build note verified ({}, signer {}, signed duration {} ms){}",
                    signed.signer_binding,
                    signed.signer,
                    signed.duration_ms,
                    signed
                        .signer_read
                        .as_ref()
                        .map(|reading| format!(
                            "  note signer: {}",
                            signer_line(reading, &row.device)
                        ))
                        .unwrap_or_default()
                ),
                (None, Some(cause)) if cause.starts_with(signed_build::SIGNED_RED) => {
                    format!("  WARNING signed build note CONTRADICTS this row: {cause:?}")
                }
                (None, Some(cause)) => format!("  signed build note refused: {cause:?}"),
                (None, None) => String::new(),
            };
            println!(
                "{}  {}  judged commit date: {}  observed: {}  {}s  commit {}{}{}{}{}",
                short(&row.device),
                if row.success { "green" } else { "red" },
                shown_time(&row.at),
                shown_time(observed),
                row.seconds,
                row.commit,
                printable(&derivation),
                printable(&under_grant),
                printable(&signer),
                printable(&signed)
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// One custody record of an admitted sibling for a derivation key, as `artifacts` reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiblingArtifact {
    /// CID of the custody Produce record this row was read from.
    #[serde(skip_serializing)]
    pub record: String,
    #[serde(skip_serializing)]
    pub key: String,
    #[serde(skip_serializing)]
    pub method: Option<String>,
    #[serde(skip_serializing)]
    pub input: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires: Option<String>,
    /// `env:requires-doc`: the requirement document [`Self::requires`] names, inline (base64url,
    /// no padding), so a device can judge the output before fetching it. The recorder's word
    /// only: a reader checks its CID against [`Self::requires`] before trusting it.
    #[serde(skip_serializing)]
    pub requires_doc: Option<String>,
    pub device: String,
    pub output: String,
    pub manifest: String,
    pub bytes: u64,
    pub commit: String,
    /// `env:release`: the bin-store release this output is one bin of, when the recorder said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    /// `env:release-bin`: which bin of [`Self::release`] this output is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_bin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// `env:gaps`: what the recorder could not measure about this output (for example
    /// `isa.x86.partial-decode`). A gap on a requirement axis leaves that axis unmeasured, so
    /// the statement in [`Self::requires`] is partial for it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<String>,
    /// `env:isa-c`: the instruction-set baseline the producer checked its build's C was compiled
    /// at (`x86-64` for `x86_64-unknown-linux-gnu`), written only after that check. The
    /// producer's word: a device draws the output only when it equals the baseline it knows for
    /// its own target. Absent from releases recorded before the producer checked, and `None`
    /// when a record carries the slot more than once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isa_c: Option<String>,
    /// `env:payload-formats`: the comma-separated formats this release's epr opens. Releases
    /// predating the slot are interpreted by the consumer as `directory-v1` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload_formats: Option<String>,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_seq: Option<u64>,
}

/// A local custody Produce or an admitted sibling's crossed custody Produce, consistent with
/// itself: its resource, subject
/// and `env:output` name one output, and it names exactly one manifest.
fn artifact_from_event(
    record: &impl std::fmt::Display,
    event: &FlowEvent,
    me: &str,
    admission: &Admission,
    heads: &HeadTable,
) -> Option<SiblingArtifact> {
    let device = match via_device(event) {
        Some(device) if device != me && admission.admits_device(device) => {
            if one_slot(event, MEASURE_SLOT)? != ARTIFACT_PRODUCE_MEASURE
                || one_slot(event, KIND_SLOT)? != ARTIFACT_PRODUCE_KIND
            {
                return None;
            }
            device
        }
        None if event.receiver.0 == me => me,
        _ => return None,
    };
    if event.action != elohim_epr_rea::ReaVerb::Produce
        || event.classified_as.first().map(String::as_str) != Some("custody-blob")
    {
        return None;
    }
    // Every value read is the record's only one of its kind: a second `env:commit` (or any
    // other) makes the record inconsistent with itself, never "the last one stands".
    let key = one_slot(event, "env:key=")?;
    let output = one_slot(event, "env:output=")?;
    let resource = event.resource.to_string();
    if output != resource || event.classified_as.get(1).map(String::as_str) != Some(output) {
        return None;
    }
    let manifest = one_slot(event, "manifest:")?;
    let gaps = match slots(event)
        .filter(|slot| slot.starts_with("env:gaps="))
        .count()
    {
        0 => Vec::new(),
        1 => one_slot(event, "env:gaps=")?
            .split(',')
            .filter(|gap| !gap.is_empty())
            .map(str::to_string)
            .collect(),
        _ => return None,
    };
    let optional = |prefix: &str| -> Option<Option<String>> {
        match slots(event).filter(|slot| slot.starts_with(prefix)).count() {
            0 => Some(None),
            1 => Some(one_slot(event, prefix).map(str::to_string)),
            _ => None,
        }
    };
    Some(SiblingArtifact {
        record: record.to_string(),
        key: key.to_string(),
        method: one_slot(event, "env:method=").map(str::to_string),
        input: one_slot(event, "env:input=").map(str::to_string),
        family: one_slot(event, "env:family=").map(str::to_string),
        requires: one_slot(event, "env:requires=").map(str::to_string),
        requires_doc: one_slot(event, "env:requires-doc=").map(str::to_string),
        device: device.to_string(),
        output: output.to_string(),
        manifest: manifest.to_string(),
        bytes: one_slot(event, "env:bytes=")?.parse().ok()?,
        commit: one_slot(event, "env:commit=")?.to_string(),
        release: one_slot(event, "env:release=").map(str::to_string),
        release_bin: one_slot(event, "env:release-bin=").map(str::to_string),
        agent_id: optional("env:agentId=")?,
        gaps,
        isa_c: one_slot(event, "env:isa-c=").map(str::to_string),
        payload_formats: optional("env:payload-formats=")?,
        at: event.occurred_at.clone(),
        head_seq: heads.devices.get(device).map(|head| head.seq),
    })
}

/// What [`sibling_artifacts`] read: the records, in flow order, and the store they came from.
#[derive(Debug)]
pub struct SiblingArtifacts {
    pub rows: Vec<SiblingArtifact>,
    /// This device's did:key.
    pub device: String,
    /// The checkout whose flow store `epr peer serve` projects and folds into.
    pub served_root: PathBuf,
}

/// The checkout whose flow store this device's daemon serves (recorded in its head table), else
/// `root`.
///
/// # Errors
///
/// [`PeerCliError::InvalidArguments`] when the recorded store is gone.
pub fn served_root(root: &Path) -> PeerResult<PathBuf> {
    let table = HeadTable::load(&peer_dir()?)?;
    if let Some(place) = table.store.as_ref().filter(|place| !place.log.is_file()) {
        return Err(PeerCliError::InvalidArguments(format!(
            "the channel store `{}` that epr peer serve recorded is gone; restart epr peer serve \
             on this device's checkout",
            place.log.display()
        )));
    }
    Ok(table
        .store
        .as_ref()
        .map_or_else(|| root.to_path_buf(), |place| place.root.clone()))
}

/// The custody records for derivation key `key` (a CID) folded from admitted sibling devices
/// into the flow store this device's daemon serves: the same `via:` and `admits_device` filter
/// as `verdicts`, never this device's own records.
///
/// # Errors
///
/// When this workspace is no device of its steward, or its flow store cannot be read.
pub fn sibling_artifacts(
    root: &Path,
    handle: Option<&str>,
    key: &str,
) -> PeerResult<SiblingArtifacts> {
    let mut found = custody_artifacts(root, handle)?;
    found
        .rows
        .retain(|row| row.device != found.device && row.key == key);
    Ok(found)
}

/// Read the same admitted custody fold for both key and output lookups, including local Produce.
pub fn custody_artifacts(root: &Path, handle: Option<&str>) -> PeerResult<SiblingArtifacts> {
    let table = HeadTable::load(&peer_dir()?)?;
    let root = served_root(root)?;
    let (device, admission) = match standing(&root, handle)? {
        Standing::Device(device) => *device,
        Standing::NotADevice(why) => return Err(PeerCliError::InvalidArguments(why)),
        Standing::Revoked(did) => {
            return Err(PeerCliError::InvalidArguments(format!(
                "{did} is revoked: this device's binding is contested"
            )))
        }
    };
    let did = device.key.did_key();
    let log = crate::flow::plane::flows_path(&root)?;
    if !log.is_file() {
        return Ok(SiblingArtifacts {
            rows: Vec::new(),
            device: did,
            served_root: root,
        });
    }
    let store = crate::flow::ledger_view::LocalFlowStore::open(&root)
        .map_err(|e| PeerCliError::Peer(PeerError::FlowStore(e)))?;
    let rows = store
        .events()
        .map_err(|e| PeerCliError::Peer(PeerError::FlowStore(e)))?
        .into_iter()
        .filter_map(|(record, event)| {
            artifact_from_event(&record, &event, &did, &admission, &table)
        })
        .collect();
    Ok(SiblingArtifacts {
        rows,
        device: did,
        served_root: root,
    })
}

/// `epr peer artifacts --key <cid>`: the custody records admitted siblings hold for one key.
fn artifacts(options: &Options) -> PeerResult<ExitCode> {
    let key = options
        .key
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            PeerCliError::InvalidArguments(format!("--key needs a value\n{}", usage()))
        })?;
    let found = sibling_artifacts(&options.root, options.handle.as_deref(), key)?;
    if options.json {
        println!("{}", serde_json::to_string_pretty(&found.rows)?);
    } else if found.rows.is_empty() {
        println!("no sibling holds an artifact for key {key}");
    } else {
        for row in &found.rows {
            println!(
                "{}  {}  {} bytes  manifest {}  commit {}  {}",
                short(&row.device),
                row.output,
                row.bytes,
                row.manifest,
                row.commit,
                row.at
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LandingIntent {
    intent: String,
    change: String,
    tree: String,
    base: String,
    class: String,
    closures: std::collections::BTreeMap<String, String>,
    raised_at: Option<u64>,
    dseq: Option<u64>,
    device: Option<String>,
    own: bool,
    announcer: Option<String>,
    device_folded_at: Option<u64>,
    chain_len: Option<u64>,
    predicted_base: Option<String>,
    verified_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rebase: Option<crate::flow::intend::VerifiedRebase>,
    moved: Option<bool>,
    regated_s: Option<u64>,
    session: Option<String>,
    state: String,
    supersedes: Option<String>,
    verified: bool,
    store_index: Option<u64>,
    settled: Vec<SettlingRow>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SettlingRow {
    kind: String,
    dseq: u64,
    landed_as: Option<String>,
    regated_s: Option<u64>,
    tip: Option<String>,
    commit: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Advisory {
    intent: String,
    via: String,
    kind: String,
    why: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CarriedBy {
    device: String,
    until: String,
    /// The claim's commitment. The lowest one keeps a miss two devices claimed at once.
    commitment: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenMissOutput {
    #[serde(flatten)]
    miss: OpenMiss,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stations: Vec<crate::flow::misses::StationEvidence>,
    carried_by: Vec<CarriedBy>,
    /// This device's own declines of this miss, one per grant it was declined under.
    declined: Vec<DeclinedBy>,
    /// Admitted siblings' declines of this miss: a reading for the requester only. No carry
    /// decision reads it (N4), and the watcher ignores it.
    sibling_declines: Vec<SiblingDeclinedBy>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SiblingDeclinedBy {
    device: String,
    grant: String,
    reason: String,
    at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeclinedBy {
    grant: String,
    reason: String,
    at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LandingIntentOutput {
    standing: String,
    device: Option<String>,
    store: Option<String>,
    intents: Vec<LandingIntent>,
    misses: Vec<OpenMissOutput>,
    settled_misses: Vec<SettledMiss>,
    #[serde(skip)]
    landing_not_checked: Vec<String>,
    advisory: Vec<Advisory>,
    error: Option<String>,
    now: u64,
    max_skew_s: u64,
    siblings_read: bool,
    siblings_why: Option<String>,
    unjoined: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

/// `epr peer intents`: the local projection of own atoms and admitted crossing events.
fn intents(options: &Options) -> PeerResult<ExitCode> {
    let table = HeadTable::load(&peer_dir()?)?;
    let root = table
        .store
        .as_ref()
        .map_or_else(|| options.root.clone(), |place| place.root.clone());
    if let Some(place) = table.store.as_ref() {
        require_recorded_flow_log(&place.log)?;
    }
    let policy = options.policy.clone().unwrap_or_else(|| {
        table.rules.as_ref().map_or_else(
            || options.root.join(POLICY_REL),
            |state| state.policy.clone(),
        )
    });
    let settlement = StewardScope::from_policy_file(&policy)?.settlement();
    let now = unix_ms();
    let standing = standing(&root, options.handle.as_deref())?;
    let (standing_word, me, admission, why) = match standing {
        Standing::Device(boxed) => {
            let (device, admission) = *boxed;
            let did = device.key.did_key();
            if !admission.admits_device(&did) {
                (
                    "not_a_device".to_string(),
                    None,
                    None,
                    Some(
                        "no PeerEndpoint row names this device's peer (run: epr actor device endpoint)"
                            .to_string(),
                    ),
                )
            } else {
                ("device".to_string(), Some(did), Some(admission), None)
            }
        }
        Standing::NotADevice(why) => ("not_a_device".to_string(), None, None, Some(why)),
        Standing::Revoked(did) => {
            return Err(PeerCliError::InvalidArguments(format!(
                "{did} is revoked: this device's binding is contested"
            )))
        }
    };
    let log = crate::flow::plane::flows_path(&root)?;
    match std::fs::metadata(&log) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let error = (standing_word == "device").then(|| {
                format!(
                    "this device has no flow store at {}; the first epr flow intend creates it",
                    root.display()
                )
            });
            return render_intents(
                options,
                LandingIntentOutput {
                    standing: standing_word,
                    device: me,
                    store: None,
                    intents: Vec::new(),
                    misses: Vec::new(),
                    settled_misses: Vec::new(),
                    landing_not_checked: Vec::new(),
                    advisory: Vec::new(),
                    error,
                    now,
                    max_skew_s: settlement.max_skew_s,
                    siblings_read: false,
                    siblings_why: None,
                    unjoined: 0,
                    why,
                },
            );
        }
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => {
            return Err(PeerCliError::InvalidArguments(format!(
                "the flow store `{}` is not a regular file",
                log.display()
            )))
        }
        Err(error) => {
            return Err(PeerCliError::InvalidArguments(format!(
                "the flow store `{}` is unreadable ({error})",
                log.display()
            )))
        }
    }
    let snapshot = crate::flow::station_crossing::RequestSnapshot::read(&root)
        .map_err(|error| PeerCliError::Peer(PeerError::FlowStore(error)))?;
    let records = &snapshot.records;
    let admits = |writer: &str| {
        admission
            .as_ref()
            .is_some_and(|allowed| allowed.admits_device(writer))
    };
    let carries = live_carries(records, &admits, me.as_deref(), now / 1000);
    // One read of which integration refs are fetched serves the probe and the report below.
    let absent = absent_integration_refs(&root);
    let landing = landing_probe_with(&root, absent.clone());
    let open = open_misses(records, &admits, me.as_deref());
    // Landing cannot be checked at all only when no integration ref is fetched here.
    let missing_remote_refs: BTreeSet<String> =
        if !open.is_empty() && absent.len() == INTEGRATION_REFS.len() {
            absent.into_iter().map(str::to_string).collect()
        } else {
            BTreeSet::new()
        };
    let (misses, settled_misses) = offerable_misses(open, &landing, now / 1000);
    let links = (!misses.is_empty()).then(|| snapshot.links(&root));
    let misses = misses
        .into_iter()
        .map(|miss| OpenMissOutput {
            stations: links
                .as_ref()
                .map(|index| index.for_miss(&miss))
                .unwrap_or_default(),
            carried_by: carried_by(&miss, &carries, me.as_deref()),
            declined: own_declines(records, &miss.event, &miss.project, &miss.closure)
                .into_iter()
                .map(|decline| DeclinedBy {
                    grant: decline.grant,
                    reason: decline.reason,
                    at: wait_until_iso(decline.at),
                })
                .collect(),
            sibling_declines: sibling_declines(
                records,
                &admits,
                me.as_deref(),
                &miss.event,
                &miss.project,
                &miss.closure,
            )
            .into_iter()
            .map(|sibling| SiblingDeclinedBy {
                device: sibling.device,
                grant: sibling.decline.grant,
                reason: sibling.decline.reason,
                at: wait_until_iso(sibling.decline.at),
            })
            .collect(),
            miss,
        })
        .collect();
    let landing_not_checked = missing_remote_refs.into_iter().collect();
    let mut rows: std::collections::BTreeMap<(String, String), LandingIntent> =
        std::collections::BTreeMap::new();
    for (index, (cid, record)) in records.iter().enumerate() {
        let FlowRecord::Intent(atom) = record else {
            continue;
        };
        let slots = &atom.resource_spec.classified_as;
        if slots.first().map(String::as_str) != Some(INTENT_TAG) {
            continue;
        }
        let Some(row) = intent_from_atom(cid, slots, index, me.as_deref(), records) else {
            continue;
        };
        rows.insert(
            (announcer_key(row.announcer.as_deref()), cid.to_string()),
            row,
        );
    }

    let mut events = Vec::new();
    for (_, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        if one_slot(event, MEASURE_SLOT) != Some(LANDING_MEASURE) {
            continue;
        }
        let Some(kind) = one_slot(event, KIND_SLOT) else {
            continue;
        };
        if kind != "raise" && !KINDS.contains(&kind) {
            continue;
        }
        let via = via_device(event).map(str::to_string);
        if let Some(writer) = via.as_deref() {
            if admission
                .as_ref()
                .is_none_or(|allowed| !allowed.admits_device(writer))
                || me.as_deref() == Some(writer)
            {
                continue;
            }
        }
        events.push((event, via));
    }

    for (event, via) in &events {
        let kind = one_slot(event, KIND_SLOT).unwrap_or_default();
        if kind == "raise" || kind == "intent" {
            join_announcement(&mut rows, event, via.as_deref(), me.as_deref(), &table)?;
        }
    }

    let mut advisory = Vec::new();
    let mut unjoined = 0_u64;
    for (event, via) in events {
        let kind = one_slot(event, KIND_SLOT).unwrap_or_default();
        if !matches!(kind, "landed" | "withdraw" | "dismiss") {
            continue;
        }
        let writer = via.or_else(|| me.clone());
        let key = (announcer_key(writer.as_deref()), event.resource.to_string());
        if let Some(row) = rows.get_mut(&key) {
            apply_settlement(row, event, kind);
            continue;
        }
        let joined = rows
            .values()
            .any(|row| row.intent == event.resource.to_string());
        if joined {
            advisory.push(Advisory {
                intent: event.resource.to_string(),
                via: writer.unwrap_or_else(|| "local".to_string()),
                kind: kind.to_string(),
                why: "not the announcing device".to_string(),
            });
        } else {
            unjoined = unjoined.saturating_add(1);
        }
    }

    let successors: Vec<(String, String)> = rows
        .values()
        .filter_map(|row| {
            Some((
                announcer_key(row.announcer.as_deref()),
                row.supersedes.clone()?,
            ))
        })
        .collect();
    for (announcer, prior) in successors {
        if let Some(row) = rows.get_mut(&(announcer, prior)) {
            if row.state == "live" {
                row.state = "superseded".to_string();
            }
        }
    }
    let mut intents: Vec<_> = rows
        .into_values()
        .filter(|row| options.all || row.state == "live")
        .collect();
    for row in &mut intents {
        row.settled
            .sort_by(|left, right| (left.dseq, &left.kind).cmp(&(right.dseq, &right.kind)));
    }
    intents.sort_by(|left, right| {
        (
            left.device.as_deref().unwrap_or_default(),
            left.dseq.or(left.store_index).unwrap_or(u64::MAX),
            left.intent.as_str(),
        )
            .cmp(&(
                right.device.as_deref().unwrap_or_default(),
                right.dseq.or(right.store_index).unwrap_or(u64::MAX),
                right.intent.as_str(),
            ))
    });
    advisory.sort_by(|left, right| {
        (&left.intent, &left.via, &left.kind).cmp(&(&right.intent, &right.via, &right.kind))
    });
    let siblings_read = standing_word == "device" && table.store.is_some();
    let siblings_why = (!siblings_read).then(|| {
        if standing_word == "device" {
            "no epr peer serve has recorded a channel store on this device; no sibling intent can have folded here"
                .to_string()
        } else {
            "this workspace is not an admitted device; only own records are read".to_string()
        }
    });
    render_intents(
        options,
        LandingIntentOutput {
            standing: standing_word,
            device: me,
            store: Some(
                std::fs::canonicalize(&root)
                    .unwrap_or(root.clone())
                    .display()
                    .to_string(),
            ),
            intents,
            misses,
            settled_misses,
            landing_not_checked,
            advisory,
            error: None,
            now,
            max_skew_s: settlement.max_skew_s,
            siblings_read,
            siblings_why,
            unjoined,
            why,
        },
    )
}

fn require_recorded_flow_log(log: &Path) -> PeerResult<()> {
    match std::fs::metadata(log) {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(PeerCliError::InvalidArguments(format!(
            "the channel store `{}` that epr peer serve recorded is not a regular file; restart epr peer serve on this device's checkout",
            log.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(PeerCliError::InvalidArguments(format!(
                "the channel store `{}` that epr peer serve recorded is gone; restart epr peer serve on this device's checkout",
                log.display()
            )))
        }
        Err(error) => Err(PeerCliError::InvalidArguments(format!(
            "the channel store `{}` that epr peer serve recorded is unreadable ({error})",
            log.display()
        ))),
    }
}

fn intent_from_atom(
    cid: &cid::Cid,
    slots: &[String],
    index: usize,
    me: Option<&str>,
    records: &[(cid::Cid, FlowRecord)],
) -> Option<LandingIntent> {
    let closures = slots
        .iter()
        .filter_map(|value| value.strip_prefix("closure:")?.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    Some(LandingIntent {
        intent: cid.to_string(),
        change: slots.get(1)?.clone(),
        tree: one_value(slots, "tree:")?.to_string(),
        base: one_value(slots, "base:")?.to_string(),
        class: one_value(slots, "class:")?.to_string(),
        closures,
        raised_at: None,
        dseq: None,
        device: me.map(str::to_string),
        own: true,
        announcer: me.map(str::to_string),
        device_folded_at: None,
        chain_len: None,
        predicted_base: None,
        verified_at: None,
        rebase: None,
        moved: None,
        regated_s: None,
        session: None,
        state: match own_state(records, cid) {
            crate::flow::intend::OwnState::Landed => "landed",
            crate::flow::intend::OwnState::Withdrawn | crate::flow::intend::OwnState::Dismissed => {
                "withdrawn"
            }
            crate::flow::intend::OwnState::Superseded => "superseded",
            crate::flow::intend::OwnState::Live => "live",
        }
        .to_string(),
        supersedes: one_value(slots, "supersedes:").map(str::to_string),
        verified: false,
        store_index: u64::try_from(index).ok(),
        settled: Vec::new(),
    })
}

fn join_announcement(
    rows: &mut std::collections::BTreeMap<(String, String), LandingIntent>,
    event: &FlowEvent,
    via: Option<&str>,
    me: Option<&str>,
    table: &HeadTable,
) -> PeerResult<()> {
    let env = landing_env(event);
    let writer = via.or(me);
    let key = (announcer_key(writer), event.resource.to_string());
    if let Some(row) = rows.get_mut(&key) {
        return apply_announcement(row, &env, one_slot(event, KIND_SLOT) == Some("intent"));
    }
    if one_slot(event, KIND_SLOT) != Some("intent") {
        return Ok(());
    }
    let Some(change) = env.get("change") else {
        return Ok(());
    };
    let writer_owned = writer.map(str::to_string);
    let mut row = LandingIntent {
        intent: event.resource.to_string(),
        change: (*change).to_string(),
        tree: env.get("tree").copied().unwrap_or_default().to_string(),
        base: env.get("base").copied().unwrap_or_default().to_string(),
        class: env.get("class").copied().unwrap_or_default().to_string(),
        closures: parse_joined_closures(env.get("closure").copied().unwrap_or_default()),
        raised_at: None,
        dseq: None,
        device: writer_owned.clone(),
        own: via.is_none(),
        announcer: writer_owned,
        device_folded_at: via.and_then(|did| table.devices.get(did).map(|head| head.folded_at)),
        chain_len: None,
        predicted_base: None,
        verified_at: None,
        rebase: None,
        moved: None,
        regated_s: None,
        session: None,
        state: "live".to_string(),
        supersedes: env.get("supersedes").map(|value| (*value).to_string()),
        verified: true,
        store_index: None,
        settled: Vec::new(),
    };
    apply_announcement(&mut row, &env, true)?;
    rows.insert(key, row);
    Ok(())
}

fn apply_announcement(
    row: &mut LandingIntent,
    env: &std::collections::BTreeMap<&str, &str>,
    verified: bool,
) -> PeerResult<()> {
    row.raised_at = env.get("at").and_then(|value| unix_slot_ms(value));
    row.dseq = env.get("dseq").and_then(|value| value.parse().ok());
    row.chain_len = env.get("chain_len").and_then(|value| value.parse().ok());
    row.predicted_base = env.get("predicted_base").map(|value| (*value).to_string());
    row.session = env.get("session").map(|value| (*value).to_string());
    if verified {
        row.verified = true;
        row.rebase = crate::flow::intend::VerifiedRebase::from_env(env)
            .map_err(|error| PeerCliError::InvalidArguments(error.to_string()))?;
        row.verified_at = env.get("verified_at").and_then(|value| unix_slot_ms(value));
    }
    Ok(())
}

fn apply_settlement(row: &mut LandingIntent, event: &FlowEvent, kind: &str) {
    let env = landing_env(event);
    let landed_as = env.get("landed_as").map(|value| (*value).to_string());
    let regated_s = env.get("regated_s").and_then(|value| value.parse().ok());
    row.settled.push(SettlingRow {
        kind: kind.to_string(),
        dseq: env
            .get("dseq")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
        landed_as: landed_as.clone(),
        regated_s,
        tip: env.get("tip").map(|value| (*value).to_string()),
        commit: env.get("commit").map(|value| (*value).to_string()),
    });
    match kind {
        "landed" => {
            row.state = "landed".to_string();
            row.moved = landed_as.as_deref().map(|value| value == "moved");
            row.regated_s = regated_s;
        }
        "withdraw" | "dismiss" if row.state != "landed" => {
            row.state = "withdrawn".to_string();
        }
        _ => {}
    }
}

fn landing_env(event: &FlowEvent) -> std::collections::BTreeMap<&str, &str> {
    slots(event)
        .filter_map(|slot| slot.strip_prefix("env:")?.split_once('='))
        .collect()
}

fn one_value<'a>(slots: &'a [String], prefix: &str) -> Option<&'a str> {
    let mut values = slots.iter().filter_map(|value| value.strip_prefix(prefix));
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

fn announcer_key(value: Option<&str>) -> String {
    value.unwrap_or("local").to_string()
}

fn render_intents(options: &Options, output: LandingIntentOutput) -> PeerResult<ExitCode> {
    if options.json {
        if options.misses {
            println!("{}", serde_json::to_string_pretty(&output.misses)?);
        } else {
            println!("{}", serde_json::to_string_pretty(&output)?);
        }
        return Ok(ExitCode::SUCCESS);
    }
    if options.misses {
        for reference in &output.landing_not_checked {
            println!("landing not checked: {reference} not fetched on this device");
        }
        if !output.settled_misses.is_empty() {
            let landing_count = output
                .settled_misses
                .iter()
                .filter(|settled| settled.by == SettledBy::Landing)
                .count();
            let wait_count = output.settled_misses.len() - landing_count;
            let landing_target = if landing_count == 0 {
                String::new()
            } else {
                " on origin/dev or origin/main".to_string()
            };
            println!(
                "{landing_count} settled by landing{landing_target}, {wait_count} past their \
                 wait-until (not offered)"
            );
        }
        if output.misses.is_empty() {
            println!("no open miss");
        } else {
            for miss in &output.misses {
                println!(
                    "miss  {}  closure {}  commit {}  from {}  p90 {}  wait-until {}  carried {}",
                    miss.miss.project,
                    miss.miss.closure.chars().take(16).collect::<String>(),
                    miss.miss.commit.chars().take(12).collect::<String>(),
                    miss.miss
                        .announcer
                        .as_deref()
                        .map_or_else(|| "local".to_string(), short),
                    miss.miss
                        .p90_s
                        .map_or_else(|| "-".to_string(), |value| format!("{value}s")),
                    miss.miss
                        .wait_until
                        .map_or_else(|| "-".to_string(), wait_until_iso),
                    carried_cell(&miss.carried_by),
                );
            }
        }
        return Ok(ExitCode::SUCCESS);
    }
    if let Some(error) = &output.error {
        println!("{error}");
    } else if output.intents.is_empty() {
        println!("no live landing intent");
    } else {
        for row in &output.intents {
            println!(
                "{}  {}  base {} → tree {}  {}  {}  {}",
                short(&row.intent),
                row.change.chars().take(9).collect::<String>(),
                row.base.chars().take(9).collect::<String>(),
                row.tree.chars().take(9).collect::<String>(),
                row.class,
                if row.verified {
                    "verified"
                } else {
                    "unverified"
                },
                row.device
                    .as_deref()
                    .map_or_else(|| "here".to_string(), short)
            );
        }
        for row in &output.advisory {
            println!(
                "  advisory: {} by {} (not the announcing device) — ignored",
                row.kind,
                short(&row.via)
            );
        }
    }
    if !output.siblings_read {
        if let Some(why) = &output.siblings_why {
            println!("siblings not read: {why}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn wait_until_iso(seconds: u64) -> String {
    i64::try_from(seconds)
        .ok()
        .and_then(|value| chrono::DateTime::<Utc>::from_timestamp(value, 0))
        .map_or_else(
            || seconds.to_string(),
            |value| value.to_rfc3339_opts(SecondsFormat::Secs, true),
        )
}

fn carried_by(miss: &OpenMiss, carries: &[LiveCarry], me: Option<&str>) -> Vec<CarriedBy> {
    carries
        .iter()
        .filter(|carry| {
            carry.intent == miss.intent
                && carry.project == miss.project
                && carry.closure == miss.closure
        })
        .map(|carry| CarriedBy {
            device: carry
                .carrier
                .as_deref()
                .or(me)
                .unwrap_or("local")
                .to_string(),
            until: wait_until_iso(carry.valid_until),
            commitment: carry.commitment.clone(),
        })
        .collect()
}

fn carried_cell(carriers: &[CarriedBy]) -> String {
    if carriers.is_empty() {
        return "-".to_string();
    }
    carriers
        .iter()
        .map(|carry| format!("by {} until {}", short(&carry.device), carry.until))
        .collect::<Vec<_>>()
        .join("; ")
}

/// How this workspace stands for the lease view.
enum Standing {
    /// A device of its steward, with the admission its roster gives.
    Device(Box<(Device, Admission)>),
    NotADevice(String),
    Revoked(String),
}

fn standing(root: &Path, handle: Option<&str>) -> PeerResult<Standing> {
    let key_file = device_key::resolve_path()?;
    if !key_file.is_file() {
        return Ok(Standing::NotADevice(format!(
            "this workspace has no device key ({})",
            key_file.display()
        )));
    }
    let did = DeviceKey::load(&key_file)?.did_key();
    match channel_standing(root, handle, &did)? {
        ChannelStanding::NotADevice(why) => Ok(Standing::NotADevice(why)),
        ChannelStanding::Revoked { .. } => Ok(Standing::Revoked(did)),
        ChannelStanding::Stands { handle } => {
            let device = Device::open(root, Some(&handle))?;
            let admission = device.admission()?;
            Ok(Standing::Device(Box::new((device, admission))))
        }
    }
}

/// The answer for a workspace that has no view: how it stands and why.
fn answer(
    options: &Options,
    mut out: serde_json::Map<String, serde_json::Value>,
    standing: &str,
    device: Option<String>,
    why: &str,
) -> PeerResult<ExitCode> {
    out.insert("standing".into(), standing.into());
    out.insert("device".into(), device.into());
    out.insert("store".into(), serde_json::Value::Null);
    out.insert("why".into(), why.into());
    if options.json {
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        println!("{standing}: {why}");
    }
    Ok(ExitCode::SUCCESS)
}

/// A did:key or CID shortened for a status line (both are ASCII).
fn short(text: &str) -> String {
    crate::actor::short_did(text)
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// `epr flow fold --from <device> --root <cid>`: fold one channel root from one admitted device
/// into this device's flow store, once, where `epr peer serve` never ran. The daemon folds every
/// newer head the same way.
pub fn fold(options: &Options, from: &str, root: &str) -> PeerResult<eprfs_peer::FoldReport> {
    let device = Device::open(&options.root, options.handle.as_deref())?;
    // Held for the fold, so no `serve` starts on this node id meanwhile either.
    let _not_serving = ServeLock::acquire(&device.peer_dir)?;
    let admission = device.admission()?;
    let node = admission.node_for(from).ok_or_else(|| {
        PeerCliError::InvalidArguments(format!(
            "{from} is not an admitted device of {}'s lineage — nothing is folded from it",
            device.lineage.handle
        ))
    })?;
    let root = eprfs_core::BlobCid::parse(root)
        .map_err(|e| PeerCliError::InvalidArguments(format!("--root {root}: {e}")))?;
    let relay = relay_from_env()?;
    let mut peer = None;
    for arg in &options.peers {
        let addr = peer_from_arg(arg)?;
        if addr.id == node {
            peer = Some(addr);
        }
    }
    let peer = match (peer, &relay) {
        (Some(peer), _) => peer,
        (None, Some(relay)) => NodeAddr::new(node).with_relay_url(relay.clone().into()),
        (None, None) => {
            return Err(PeerCliError::InvalidArguments(format!(
                "no address for {from}: set EPR_PEER_RELAYS or pass --peer <node_id>@<ip:port>"
            )))
        }
    };
    let allow = allow_list(options)?;
    for line in missing_shape_lines(&allow) {
        eprintln!("epr flow fold: {line}");
    }
    let table = HeadTable::load(&device.peer_dir)?;
    // A fold beside the daemon's own could hide a stop: both write the head table, and the one
    // that saves last can drop a mark or a refusal the other saved.
    if table.store.is_some() {
        return Err(PeerCliError::InvalidArguments(
            "`epr peer serve` has run on this device, and from then on nothing is folded by hand, \
             also while it is stopped. Start it, and it folds what that device announces"
                .into(),
        ));
    }
    let since = table.devices.get(from).map(|head| head.root.clone());
    let key = PeerKey::load_or_generate(&device.peer_dir)?;
    let store = crate::flow::ledger_view::open_raw_for_crossing(&options.root)
        .map_err(|e| PeerCliError::Peer(PeerError::FlowStore(e)))?;
    let reader = device.key.did_key();
    let state_dir = device.peer_dir.clone();
    let runtime = runtime()?;
    let report = runtime.block_on(async move {
        let endpoint = eprfs_peer::bind(&key, relay, vec![]).await?;
        let target = eprfs_peer::FoldTarget {
            device: from,
            since: since.as_ref(),
            root: &root,
            // Admission was read from this checkout's roster at the start of this one-shot fold.
            admission: None,
            reader: eprfs_peer::FoldReader {
                device: &reader,
                state_dir: &state_dir,
            },
        };
        let folded = eprfs_peer::fold_root(
            &endpoint,
            peer,
            target,
            &store,
            &allow,
            &eprfs_core::TreeLimits::default(),
            &eprfs_peer::FoldLimits::default(),
        )
        .await;
        endpoint.close().await;
        Ok::<_, PeerCliError>(folded?)
    })?;
    let mut table = HeadTable::load(&device.peer_dir)?;
    let nacks = table.nacks.entry(from.to_string()).or_default();
    nacks
        .refused
        .extend(report.outcome.refused_cids.iter().map(ToString::to_string));
    nacks
        .quarantined
        .extend(report.quarantined.iter().map(|entry| entry.cid.to_string()));
    table.save(&device.peer_dir)?;
    // Review of 592cddbc25, finding 9: a one-shot fold has no verified head sequence to cache a
    // statement under, so it says the binding still waits for the daemon.
    if report.binding.is_some() {
        eprintln!(
            "epr peer: the sender's serve statement was read but not cached: a one-shot fold has \
             no verified head sequence; the serving daemon caches it from an accepted head"
        );
    }
    Ok(report)
}

#[cfg(test)]
mod withheld_contract {
    /// Confirm review of the Phase B fixes: counting withheld crossings at serve startup never
    /// creates a flow log in a checkout that has none.
    #[test]
    fn counting_withheld_crossings_never_creates_a_log() {
        let dir = tempfile::tempdir().unwrap();
        let allow = eprfs_peer::CrossingAllowList::from_policy(
            &serde_json::json!({}),
            &eprfs_peer::ShapeRegistry::none(),
        )
        .unwrap();
        assert!(super::withheld_crossings(dir.path(), &allow)
            .unwrap()
            .is_empty());
        assert!(!dir.path().join(".eprfs").exists());
    }
}

#[cfg(test)]
mod status_contract {
    fn filling() -> eprfs_peer::EventList {
        eprfs_peer::EventList {
            events: 17_310,
            bytes: 2_371_491,
            limit: 4_194_304,
            at: 1_000_000,
            pace: eprfs_peer::Pace {
                held: 17_310,
                week: 5_397,
                fortnight: 8_456,
                span_days: 14,
            },
            parts: 0,
        }
    }

    #[test]
    fn each_device_line_says_how_full_how_old_and_what_to_do() {
        use super::*;
        let device = "did:key:z6MkLaptopDevice1234567890";
        let list = filling();
        let lines = event_list_lines(device, Some(&list), false, 1_012_000);
        assert_eq!(
            lines[0],
            format!(
                "{}: event list 56% full: 2,371,491 of 4,194,304 bytes, 17,310 events; 17 to 22 \
                 days left at the rate of the last 7 and 14 days; measured 12s ago",
                short(device)
            )
        );
        assert!(
            lines[1].contains("Send fewer `berth say` notes"),
            "{lines:?}"
        );

        // A failing projection whose size fits is not shown as the size now; one that is over the
        // limit is, since that is the size that was just refused.
        let failing = event_list_lines(device, Some(&list), true, 1_012_000);
        assert!(failing[0].ends_with("the list may be larger now)"));
        let over = eprfs_peer::EventList {
            events: 30_620,
            bytes: 4_194_961,
            ..list
        };
        let lines = event_list_lines(device, Some(&over), true, 1_012_000);
        assert!(lines[0].contains("event list FULL: 4,194,961 of 4,194,304 bytes"));
        assert!(!lines[0].contains("days left") && !lines[0].contains("may be larger"));
        assert!(
            lines[1].contains("Do not restart its peer daemon"),
            "{lines:?}"
        );

        let split = eprfs_peer::EventList { parts: 2, ..list };
        let lines = event_list_lines(device, Some(&split), false, 1_012_000);
        assert!(
            lines[0].contains("17,310 events (the fullest read of its main list and 2 parts); no"),
            "{lines:?}"
        );

        let quiet = eprfs_peer::EventList {
            events: 100,
            bytes: 13_721,
            ..list
        };
        assert_eq!(event_list_lines(device, Some(&quiet), false, 0).len(), 1);
        assert!(event_list_lines(device, None, false, 0)[0].contains("not measured yet"));
    }

    fn rules_state(digit: char) -> eprfs_peer::RulesState {
        let digest = digit.to_string().repeat(64);
        eprfs_peer::RulesState {
            digest: serde_json::from_value(serde_json::json!(digest)).expect("rules digest"),
            policy: "pool-policy.json".into(),
            loaded_at: 1,
            pending: None,
        }
    }

    #[test]
    fn unreachable_fold_status_line_names_reason_class_and_recorded_age() {
        use super::*;
        let device = "did:key:z6MkLaptopDevice1234567890";
        let counters: eprfs_peer::ChannelCounters = serde_json::from_value(serde_json::json!({
            "projection_failures": 0,
            "last_projection_error": null,
            "fold_failures": 2,
            "fold_failures_ours": 1,
            "fold_failures_invalid": 1,
            "last_fold_failure": {
                "device": device,
                "seq": 9,
                "at": 12_000,
                "class": "ours",
                "reason": "the peer's tier did not answer for root bafyfixture"
            },
            "oversized_events": 3,
            "over_budget_folds": 4,
            "refused_connections": {},
            "refused_strangers": 0
        }))
        .expect("persisted counters");

        assert_eq!(
            folds_line(&ChannelStatus::from(&counters), 17_000).as_deref(),
            Some(
                format!(
                    "folds  failed 2 (ours 1, invalid 1; last: {} seq 9, 5s ago, ours: the \
                     peer's tier did not answer for root bafyfixture)  oversized events 3  over \
                     budget 4",
                    short(device)
                )
                .as_str()
            )
        );
    }

    #[test]
    fn peer_status_contract_accepts_fold_failure_fields_and_older_output() {
        let schema: serde_json::Value = serde_json::from_str(include_str!(
            "../../../sdk/schemas/v1/views/peer-cli-status.schema.json"
        ))
        .expect("status schema");
        let validator = jsonschema::validator_for(&schema).expect("valid schema");
        let current = serde_json::json!({
            "cliCid": null,
            "daemonCids": [],
            "daemonDiffers": false,
            "handle": "fixture",
            "chainRoot": "fixture",
            "device": "did:key:fixture",
            "nodeId": null,
            "ownSeq": null,
            "rules": null,
            "devices": [],
            "dropped": {
                "unadmitted": 0,
                "forged": 0,
                "rollback": 0,
                "replayed": 0,
                "malformed": 0
            },
            "channel": {
                "projection_failures": 0,
                "last_projection_error": null,
                "fold_failures": 1,
                "foldFailuresOurs": 1,
                "foldFailuresInvalid": 0,
                "lastFoldFailure": {
                    "device": "did:key:sender",
                    "seq": 7,
                    "at": 12_000,
                    "class": "ours",
                    "reason": "the peer's tier did not answer for the signed root"
                },
                "oversized_events": 0,
                "over_budget_folds": 0,
                "refused_connections": {},
                "refused_strangers": 0
            },
            "refusedConnections": [],
            "refusedStrangers": 0,
            "withheldCrossings": [],
            "artifactGate": null
        });
        validator
            .validate(&current)
            .expect("current output with fold failure fields validates");

        let mut older = current;
        let channel = older["channel"].as_object_mut().expect("channel");
        for field in ["foldFailuresOurs", "foldFailuresInvalid", "lastFoldFailure"] {
            channel.remove(field);
        }
        validator
            .validate(&older)
            .expect("older output without fold failure fields validates");
    }

    #[test]
    fn peer_status_separates_current_crossing_drops_from_rules_history() {
        use super::*;
        let dir = tempfile::tempdir().expect("state dir");
        let mut table = HeadTable::default();
        let rules_a = rules_state('a');
        let rules_b = rules_state('b');
        table.record_crossing_drop(
            rules_a.digest.as_str(),
            "did:key:zSender",
            "dev-landing@1",
            "misses",
            11,
        );
        table.record_crossing_drop(
            rules_a.digest.as_str(),
            "did:key:zSender",
            "dev-landing@1",
            "misses",
            19,
        );
        table.rules = Some(rules_b.clone());
        table.save(dir.path()).expect("persist counts");

        let loaded = HeadTable::load(dir.path()).expect("load counts");
        let status = crossing_drop_status(&loaded);
        assert_eq!(
            serde_json::to_value(&status).expect("json"),
            serde_json::json!({
                "current": [],
                "history": [{
                    "rules": rules_a.digest.as_str(),
                    "count": 2,
                    "lastSeen": 19
                }]
            })
        );
        assert_eq!(
            crossing_drop_history_line(&status.history[0]),
            "2 events dropped before 1970-01-01T00:00:00.019Z under rules aaaaaaaa"
        );

        table.record_crossing_drop(
            rules_b.digest.as_str(),
            "did:key:zSender",
            "dev-landing@1",
            "misses",
            23,
        );
        let status = crossing_drop_status(&table);
        assert_eq!(status.current.len(), 1);
        assert_eq!(
            crossing_drop_line(&status.current[0]),
            "dropped 1 events of kind dev-landing@1/misses from did:key:zSender: not in this \
             device's crosses"
        );
    }

    #[test]
    fn peer_status_caps_current_crossing_drop_rows_at_five() {
        use super::*;
        let mut table = HeadTable::default();
        let rules = rules_state('c');
        table.rules = Some(rules.clone());
        for index in 0..eprfs_peer::MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP + 2 {
            table.record_crossing_drop(
                rules.digest.as_str(),
                "did:key:zSender",
                "dev-landing@1",
                &format!("kind-{index}"),
                u64::try_from(index).unwrap(),
            );
        }

        let status = crossing_drop_status(&table);
        assert_eq!(status.current.len(), 5);
        assert_eq!(
            crossing_drop_more_line(status.current_more).as_deref(),
            Some("… and 27 more")
        );
        let overflow = status.overflow.as_ref().expect("overflow line");
        assert_eq!(
            serde_json::to_value(overflow).expect("json"),
            serde_json::json!({
                "count": 2,
                "firstSeen": 32,
                "lastSeen": 33
            })
        );
        assert_eq!(
            crossing_drop_overflow_line(overflow),
            "dropped 2 additional events beyond the 32 persisted crossing-drop rows for these \
             rules"
        );
    }

    #[test]
    fn peer_status_carries_evicted_crossing_drop_totals_as_history() {
        use super::*;
        let mut table = HeadTable::default();
        table.record_crossing_drop("rules-a", "did:key:zSender", "measure", "kind", 10);
        table.record_crossing_drop("rules-a", "did:key:zSender", "measure", "kind", 11);
        table.record_crossing_drop("rules-b", "device-b", "measure", "kind", 20);
        table.record_crossing_drop("rules-c", "device-c", "measure", "kind", 30);
        table.record_crossing_drop("rules-d", "device-d", "measure", "kind", 40);

        let status = crossing_drop_status(&table);
        assert_eq!(status.evicted.len(), 1);
        assert_eq!(
            serde_json::to_value(&status.evicted[0]).expect("json"),
            serde_json::json!({
                "device": "did:key:zSender",
                "count": 2,
                "lastSeen": 11
            })
        );
        assert_eq!(
            evicted_crossing_drop_history_line(&status.evicted[0]),
            "2 earlier events from did:key:zSender under evicted rules"
        );
    }

    #[test]
    fn peer_machine_status_contract_includes_daemon_identity() {
        use super::*;
        let cid = eprfs_core::BlobCid::compute_raw(b"daemon").to_string();
        let value = serde_json::to_value(StatusOutcome {
            cli_cid: Some(eprfs_core::BlobCid::compute_raw(b"cli").to_string()),
            daemon_cids: vec![cid],
            daemon_differs: true,
            handle: "fixture".into(),
            chain_root: "fixture".into(),
            device: "device".into(),
            node_id: None,
            own_seq: None,
            rules: None,
            devices: vec![DeviceStatus {
                device: "other".into(),
                node_id: "node".into(),
                seq: Some(1),
                root: None,
                age_s: None,
                heard_age_s: None,
                folded_age_s: None,
                probe_ok: None,
                probe_unsupported: None,
                probe_age_s: None,
                resubscriptions: 0,
                connection_resets: 0,
                events_folded: 0,
                acked: None,
                sent_drops: None,
                coverage: None,
                event_list: Some(filling()),
            }],
            dropped: Default::default(),
            crossing_drops: CrossingDropStatus::default(),
            channel: Default::default(),
            refused_connections: vec![RefusedConnections {
                node_id: "stranger".into(),
                device: None,
                count: 1,
            }],
            refused_strangers: 1,
            withheld_crossings: vec![WithheldCrossing {
                measure: "artifact-produce@1".into(),
                kind: "produce".into(),
                events: 2,
            }],
            missing_shapes: Vec::new(),
            station_records_uncrossed: None,
            artifact_gate: Some(eprfs_peer::ArtifactGateCounts {
                since: "2026-11-01T00:00:00Z".into(),
                reach_draws: 1,
                row_draws: 0,
                slotless_designated: 2,
            }),
            follow_outcomes: follow_outcome_fixtures(),
            landing_halts: 1,
            event_list: Some(filling()),
        })
        .expect("serialize status");
        let schema: serde_json::Value = serde_json::from_str(include_str!(
            "../../../sdk/schemas/v1/views/peer-cli-status.schema.json"
        ))
        .expect("status schema");
        let validator = jsonschema::validator_for(&schema).expect("valid schema");
        validator
            .validate(&value)
            .expect("serialized status matches schema");
        assert!(
            !value.to_string().contains("17310"),
            "the list stays out of --json"
        );
        for field in ["cliCid", "daemonCids", "daemonDiffers"] {
            let mut bad = value.clone();
            bad.as_object_mut().expect("object").remove(field);
            assert!(!validator.is_valid(&bad), "missing {field}");
        }
        let mut bad = value.clone();
        bad["daemonCids"] = serde_json::json!(["sha256:legacy"]);
        assert!(!validator.is_valid(&bad));
        // Each follow state is distinct on the wire: no record is a bare null.
        let states: Vec<_> = value["followOutcomes"]
            .as_array()
            .expect("follow outcomes")
            .iter()
            .map(|row| row["state"].as_str().expect("state").to_owned())
            .collect();
        assert_eq!(
            states,
            [
                "never",
                "recorded",
                "in-progress",
                "unknown",
                "interrupted",
                "corrupt",
                "unavailable"
            ]
        );
        let mut bad = value.clone();
        bad["followOutcomes"][0]["record"] = serde_json::Value::Null;
        assert!(!validator.is_valid(&bad), "never carries no record");
        let mut bad = value.clone();
        bad["followOutcomes"][1]["record"]["outcome"] = serde_json::json!("crashed");
        assert!(!validator.is_valid(&bad), "outcome is a closed vocabulary");
        for (row, why) in [(3, "unknown"), (4, "interrupted"), (5, "corrupt")] {
            let mut bad = value.clone();
            bad["followOutcomes"][row]
                .as_object_mut()
                .expect("row")
                .remove("detail");
            assert!(!validator.is_valid(&bad), "{why} names its detail");
        }
        // Output from a CLI that predates follow outcomes and the richer per-peer recovery
        // fields still validates.
        let mut older = value;
        older
            .as_object_mut()
            .expect("status")
            .remove("followOutcomes");
        let older_device = older["devices"][0]
            .as_object_mut()
            .expect("older device row");
        for field in [
            "heardAgeS",
            "foldedAgeS",
            "probeOk",
            "probeUnsupported",
            "probeAgeS",
            "resubscriptions",
            "connectionResets",
        ] {
            older_device.remove(field);
        }
        assert!(
            validator.is_valid(&older),
            "followOutcomes and richer recovery fields are optional"
        );
    }

    fn follow_outcome_fixtures() -> Vec<super::follow_status::ToolFollow> {
        use super::follow_status::ToolFollow;
        use elohim_device_runtime::bin_store::{FollowOutcome, FollowRecord};
        let cid = eprfs_core::BlobCid::compute_raw(b"head").to_string();
        let record = |outcome| FollowRecord {
            version: 1,
            attempt: "1-2-3".into(),
            started_at: "2026-11-15T10:00:00Z".into(),
            ended_at: (outcome != FollowOutcome::Pending).then(|| "2026-11-15T10:00:01Z".into()),
            owner_pid: 1,
            owner_start_time: Some("42".into()),
            source: "/projects/elohim".into(),
            commit: Some("a".repeat(40)),
            mode: "apply".into(),
            prior_cid: Some(cid.clone()),
            candidate_cid: None,
            result_cid: Some(cid.clone()),
            outcome,
            kind: Some("non-descendant".into()),
            reason: Some("HEAD does not descend from the landed head".into()),
        };
        vec![
            ToolFollow::Never { tool: "epr".into() },
            ToolFollow::Recorded {
                tool: "brit".into(),
                record: record(FollowOutcome::Refused),
            },
            ToolFollow::InProgress {
                tool: "epr".into(),
                record: record(FollowOutcome::Pending),
            },
            ToolFollow::Unknown {
                tool: "epr".into(),
                record: record(FollowOutcome::Pending),
                detail: "process table /proc is unavailable".into(),
            },
            ToolFollow::Interrupted {
                tool: "epr".into(),
                record: record(FollowOutcome::Pending),
                detail: "owner process 1 has exited".into(),
            },
            ToolFollow::Corrupt {
                tool: "epr".into(),
                detail: "expected value at line 1".into(),
            },
            ToolFollow::Unavailable {
                tool: "*".into(),
                detail: "tool registry: missing".into(),
            },
        ]
    }

    #[test]
    // Status reads the daemon's recorded policy from the per-device head table, never a
    // checkout's own pool-policy.json, so every worktree on a device reports one digest.
    fn status_reports_the_daemons_loaded_rules_and_reloading_on_change() {
        use super::*;
        let policy = tempfile::NamedTempFile::new().expect("policy");
        let first = serde_json::json!({
            "berth": {"channel": {"crosses": {"dev-berth-events@1": ["claim"]}}}
        });
        std::fs::write(
            policy.path(),
            serde_json::to_vec_pretty(&first).expect("policy JSON"),
        )
        .expect("write policy");
        let loaded = Rules::from_policy_file(
            policy.path(),
            &crate::flow::station_crossing::shape_registry(),
        )
        .expect("rules")
        .digest();
        let state = RulesState {
            digest: loaded.clone(),
            policy: policy.path().to_path_buf(),
            loaded_at: 1,
            pending: None,
        };
        let loaded_status = rules_status(Some(&state)).expect("rules status");
        assert_eq!(loaded_status.digest, loaded.as_str());
        assert_eq!(loaded_status.state, "loaded");
        assert_eq!(loaded_status.event_parts, Some(false));

        let changed = serde_json::json!({
            "berth": {"channel": {"crosses": {
                "dev-berth-events@1": ["claim", "release"]
            }, "event_parts": "on"}}
        });
        std::fs::write(
            policy.path(),
            serde_json::to_vec_pretty(&changed).expect("changed policy JSON"),
        )
        .expect("change policy");
        let reloading = rules_status(Some(&state)).expect("rules status");
        assert_eq!(reloading.state, "reloading");
        assert_eq!(reloading.event_parts, Some(true));
        std::fs::write(policy.path(), "{").expect("spoil policy");
        let spoilt = rules_status(Some(&state)).expect("rules status");
        assert_eq!(spoilt.event_parts, None);
    }

    fn crossing_record(
        measure: &str,
        kind: &str,
        via: Option<&str>,
        seed: &str,
    ) -> elohim_epr_rea::FlowEvent {
        use elohim_epr_rea::{atom_cid, AgentRef, FlowEvent, Magnitude, ReaVerb};
        let output = eprfs_core::BlobCid::compute_bytes(seed.as_bytes());
        let mut classified_as = vec![
            "custody-blob".to_string(),
            output.to_string(),
            format!("measure:{measure}"),
            format!("reason:{kind}"),
        ];
        classified_as.extend(via.map(|device| format!("via:{device}")));
        FlowEvent {
            action: ReaVerb::Produce,
            provider: AgentRef("builder".into()),
            receiver: AgentRef("device".into()),
            resource: *output.as_cid(),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "bytes".into(),
            },
            process: None,
            in_scope_of: atom_cid(&"scope").expect("scope"),
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: "2026-11-12T00:00:00Z".into(),
            classified_as,
        }
    }

    #[test]
    // The K9 receipt's defect 1: a policy behind dev lacks artifact-produce@1, so this device's
    // build records stay local with nothing said. The stale policy now names them; dev's does not.
    fn a_policy_that_omits_a_recorded_crossing_measure_is_named_and_a_current_one_is_silent() {
        use super::*;
        let root = tempfile::tempdir().expect("root");
        let mut store = elohim_epr_rea::SidecarFlowStore::open(root.path()).expect("store");
        for event in [
            crossing_record("artifact-produce@1", "produce", None, "first"),
            crossing_record("artifact-produce@1", "produce", None, "second"),
            // A sibling's record folded here was never this device's to cross.
            crossing_record(
                "artifact-produce@1",
                "produce",
                Some("did:key:sibling"),
                "theirs",
            ),
            // A measure nobody declared as crossing-intent stays local without comment.
            crossing_record("cleanup-pressure-reset@1", "observation", None, "local"),
        ] {
            store.append(FlowRecord::Event(event)).expect("append");
        }
        let stale = CrossingAllowList::new(
            [("dev-berth-events@1", ["claim", "release"])],
            &crate::flow::station_crossing::shape_registry(),
        );
        let withheld = withheld_crossings(root.path(), &stale).expect("withheld");
        assert_eq!(
            withheld,
            vec![WithheldCrossing {
                measure: "artifact-produce@1".into(),
                kind: "produce".into(),
                events: 2,
            }]
        );
        let lines = withheld_lines(&withheld, Path::new("/checkout/pool-policy.json"));
        assert_eq!(lines.len(), 1);
        for needle in [
            "crossing WITHHELD: 2 `artifact-produce@1` produce record(s)",
            "/checkout/pool-policy.json berth.channel.crosses",
            "--policy",
        ] {
            assert!(lines[0].contains(needle), "{}", lines[0]);
        }

        let current = CrossingAllowList::new(
            [
                ("dev-berth-events@1", vec!["claim", "release"]),
                ("artifact-produce@1", vec!["produce"]),
            ],
            &crate::flow::station_crossing::shape_registry(),
        );
        assert!(withheld_crossings(root.path(), &current)
            .expect("withheld")
            .is_empty());
    }

    #[test]
    // Carry-trial-7: a daemon serving a policy copy older than dev withheld this device's grant and
    // carrier records, so the lander folded no grant and refused every carried verdict, and nothing
    // said so. The stale policy now names both kinds; a landing kind it omits stays unnamed.
    fn a_policy_that_omits_carry_grant_or_carrier_records_is_named() {
        use super::*;
        let root = tempfile::tempdir().expect("root");
        let mut store = elohim_epr_rea::SidecarFlowStore::open(root.path()).expect("store");
        for event in [
            crossing_record(DEV_LANDING_MEASURE, "grant", None, "g"),
            crossing_record(DEV_LANDING_MEASURE, "carried", None, "c1"),
            crossing_record(DEV_LANDING_MEASURE, "carried", None, "c2"),
            crossing_record(DEV_LANDING_MEASURE, "carry", None, "claim"),
            crossing_record(DEV_LANDING_MEASURE, "carry-declined", None, "local"),
        ] {
            store.append(FlowRecord::Event(event)).expect("append");
        }
        let stale = CrossingAllowList::new(
            [(DEV_LANDING_MEASURE, ["carry"])],
            &crate::flow::station_crossing::shape_registry(),
        );
        assert_eq!(
            withheld_crossings(root.path(), &stale).expect("withheld"),
            vec![
                WithheldCrossing {
                    measure: DEV_LANDING_MEASURE.into(),
                    kind: "carried".into(),
                    events: 2,
                },
                WithheldCrossing {
                    measure: DEV_LANDING_MEASURE.into(),
                    kind: "grant".into(),
                    events: 1,
                },
            ]
        );
        let current = CrossingAllowList::new(
            [(DEV_LANDING_MEASURE, ["carry", "grant", "carried"])],
            &crate::flow::station_crossing::shape_registry(),
        );
        assert!(withheld_crossings(root.path(), &current)
            .expect("withheld")
            .is_empty());
    }

    #[test]
    // The repository's own policy crosses every crossing-intent measure the CLI writes: a new
    // one added to the code without its policy row fails here, before a device runs it.
    fn the_repository_policy_crosses_every_crossing_intent_measure() {
        use super::*;
        let policy = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .join(POLICY_REL);
        let allow = CrossingAllowList::from_policy_file(
            &policy,
            &crate::flow::station_crossing::shape_registry(),
        )
        .expect("repository policy");
        let record = crossing_record(ARTIFACT_PRODUCE_MEASURE, ARTIFACT_PRODUCE_KIND, None, "x");
        assert!(allow
            .withheld([&record], &CROSSING_INTENT_MEASURES)
            .is_empty());
        for kind in DEV_LANDING_INTENT_KINDS {
            let record = crossing_record(DEV_LANDING_MEASURE, kind, None, kind);
            assert!(
                allow
                    .withheld([&record], &CROSSING_INTENT_MEASURES)
                    .is_empty(),
                "{kind}"
            );
        }
    }
}

#[cfg(test)]
mod serve_lock_tests {
    use super::{ServeLock, EXIT_SERVE_LOCK_HELD, SERVE_LOCK_HELD_LINE};
    #[cfg(unix)]
    use crate::fork_test::park_child_before_exec;
    use std::path::Path;

    fn record(dir: &Path, text: &str) {
        std::fs::write(dir.join(ServeLock::FILE_NAME), text).unwrap();
    }

    fn own_start() -> u64 {
        elohim_device_runtime::session::process_start_time(
            &elohim_device_runtime::session::proc_root(),
            std::process::id(),
        )
        .expect("this test process has a start time")
    }

    #[test]
    fn a_recorded_holder_reads_back_as_this_process() {
        let dir = tempfile::tempdir().unwrap();
        let lock = ServeLock::acquire(dir.path()).unwrap();
        lock.record_holder().unwrap();
        assert_eq!(ServeLock::holder(dir.path()), Some(std::process::id()));
        // A second record replaces the first rather than appending to it.
        lock.record_holder().unwrap();
        let text = std::fs::read_to_string(dir.path().join(ServeLock::FILE_NAME)).unwrap();
        assert_eq!(text, format!("{} {}\n", std::process::id(), own_start()));
    }

    /// Dropping the serving guard ends ownership even while a child forked by another thread is
    /// paused before exec with its inherited descriptor copy.
    #[cfg(unix)]
    #[test]
    fn a_serve_lock_ends_despite_a_forked_child() {
        let dir = tempfile::tempdir().unwrap();
        let lock = ServeLock::acquire(dir.path()).unwrap();
        let (mut release, child) = park_child_before_exec();
        drop(lock);
        let reacquired = ServeLock::acquire_within(dir.path(), std::time::Duration::ZERO);
        assert!(reacquired.is_ok(), "{reacquired:?}");
        release.release();
        child.join();
    }

    #[test]
    fn a_reused_pid_names_nobody() {
        let dir = tempfile::tempdir().unwrap();
        record(
            dir.path(),
            &format!("{} {}\n", std::process::id(), own_start() + 1),
        );
        assert_eq!(ServeLock::holder(dir.path()), None);
    }

    #[test]
    fn a_pid_only_record_names_nobody() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), &format!("{}\n", std::process::id()));
        assert_eq!(ServeLock::holder(dir.path()), None);
    }

    #[test]
    fn an_empty_absent_or_garbage_record_names_nobody() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(ServeLock::holder(dir.path()), None, "absent");
        for text in [
            "",
            "\n",
            "not-a-pid 12\n",
            "-1 12\n",
            &format!("{} {} extra\n", std::process::id(), own_start()),
        ] {
            record(dir.path(), text);
            assert_eq!(ServeLock::holder(dir.path()), None, "{text:?}");
        }
    }

    #[test]
    fn the_stable_refusal_line_names_the_exit_code() {
        assert!(SERVE_LOCK_HELD_LINE.contains(&format!("(exit {EXIT_SERVE_LOCK_HELD})")));
        assert!(!SERVE_LOCK_HELD_LINE.contains('\n'));
    }
}

#[cfg(test)]
mod custody_slot_tests;
#[cfg(test)]
mod serve_check_seam_tests;
