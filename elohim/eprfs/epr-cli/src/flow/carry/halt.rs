//! `epr flow halt`, `halts`, `unhalt` and `accept-doubt`: a stop on peer landing that any of a person's devices can
//! pull, and the one reading of it that `admit-update` asks before it admits anything.
//!
//! A `halt` is a `dev-landing@1` event on the repository. An `unhalt` is one on the halt's own CID,
//! the one its device gave it. Both cross under a floor no policy can withhold
//! ([`eprfs_peer::LANDING_STOP_KINDS`]). A halt stands until an unhalt names it: no clock, order,
//! author, silence or retirement ends one. Whether one stands is derived on every read.
//!
//! A halt counts wherever it stands in the log. An unhalt counts only when it was recorded here, or
//! when the roster admits the device it came from and it lies inside the last whole fold of that
//! device. A fold cut short may have brought a device's unhalt and not yet the halt that device
//! pulled beside it. When a device leaves the roster, a halt that only its unhalt had lifted stands
//! again, until it is lifted here. Its own halts still count.
//!
//! Even a whole fold counts records that an unfinished fold of another root left. So nothing is
//! clear until each admitted device whose records were folded, or that named another root, has
//! itself said that the root recorded here is its latest. `epr peer serve` asks, and keeps the
//! devices that have not said so in `channel.unsettled` of the head table. Only a device whose doubt
//! a person accepted may never have said it.
//!
//! `accept-doubt` is that act. It records who asked for what, and asks the running `epr peer serve`
//! to take away the mark of one device, and its refused and quarantined records, exactly as they were
//! shown. That daemon does it only for such a record, and records that it did. It ends no stop.
//! Neither record names a measure, so they cross under no policy and no reader takes one for a stop.
//! `halts` lists the acceptances that still stand in for a device's own answer.
//!
//! Two pure readings decide, over records already read, so a caller can run them under a lock just
//! before a ref moves: [`standing`] and [`view`]. Read the head table before the log: a log read
//! first may lack a halt whose fold the table already counts. [`reading`] is both, for one device.
//!
//! `epr flow grant-end` ends one landing grant or takes back one carry grant. It is no stop and has no
//! lift. The reader of each kind judges it ([`super::landing_grant`], [`super::grant_end`]).
//!
//! What this does not do:
//!
//! - A device that is only silent blocks nothing. It is named in `notHeard`, and a halt it holds
//!   takes effect here when it is next heard.
//! - A device whose own log lost a stop confirms no root while it can see the loss. It cannot when
//!   its head table was lost too, or since it announced 1,024 more roots; then it confirms a root
//!   that lacks the stop.
//! - A head table that was lost, or put back from an older copy, has lost its marks as well.
//! - An unhalt and an accepted doubt ask for a terminal and a typed code. A program can drive a
//!   terminal, and any program that can write the log or the head table can do without, so neither
//!   proves that a person acted. A program of the same user can also forge both the record of who
//!   asked and the request to `epr peer serve`. It then leaves that record, which names it or lies.
//! - Ordinary pushes, gates, hooks and the mirror push never ask.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, IsTerminal, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat, Utc};
use cid::Cid;
use elohim_epr_rea::store::FlowRecordPrefix;
use elohim_epr_rea::{FlowEvent, FlowRecord, FlowStore, ReaVerb};
use eprfs_core::BlobCid;
use eprfs_peer::{
    accept_queue_dir, ensure_queue_dir, fetch_done_path, fetch_request_path, quarantine_file,
    quarantine_reasons, read_queue_file, slots, via_device, write_queue_file, AcceptAnswer,
    AcceptRequest, CrossingAllowList, FetchRequest, FoldCoverageState, HeadTable, LeaseStore,
    Rules, ShapeRegistry, ShownDoubt, DOUBT_ASKED, LANDING_MEASURE,
};
use serde::Serialize;

use super::grant::{commitments_for_clause_in, read_records};
use super::grant_end::{original_cid, states_a_carry_grant, GRANT_END_KIND};
use super::update::{heads_moved, last_look, read_fold};
use super::{unix_ms, DeviceFold};
use crate::flow::intend::{self, event_env, event_record, next_dseq, EventCommon};
use crate::flow::ledger_view::{decode_for_crossing, LocalFlowStore};
use crate::flow::measures::{default_measures, MeasureRef, Registry};
use crate::flow::note::{resolve_attribution, MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::station_crossing::shape_registry;
use crate::flow::{
    head_commit_provenance, parse_global, plane, repository_agent, repository_scope,
    resolve_session, wants_help, FlowError, FlowResult,
};

pub(in crate::flow) const HALT_USAGE: &str = "epr flow halt --why <one line> [--json] \
    (stop peer landing on every device of yours; exit 0 `epr peer serve` took it into a head it \
    signed to announce, 3 recorded here and not sent, 2 not recorded. `epr flow halts` says later \
    which devices hold it. A device that is cut off stops when it next hears this one)";
pub(in crate::flow) const HALTS_USAGE: &str = "epr flow halts [--json] \
    (exit 0 clear, 3 halted, 1 unknown, 2 unreadable)";
pub(in crate::flow) const UNHALT_USAGE: &str =
    "epr flow unhalt <halt-cid> --why <one line> [--json] \
    (lift one stop, by the CID `epr flow halts` prints; asks at a terminal for a typed code, which \
    does not prove that a person acted; exit 0, 3 and 2 as for halt)";

pub(in crate::flow) const ACCEPT_DOUBT_USAGE: &str =
    "epr flow accept-doubt <device> --why <one line> [--json] \
    (accept that this device may lack a record of that one, by the did `epr flow halts` prints, after \
    you asked there whether it pulled a stop; asks at a terminal for a typed code, which does not \
    prove that a person acted; `epr peer serve` must run; exit 0 accepted, 2 nothing accepted, 1 \
    `epr peer serve` took it and did not answer)";

pub(in crate::flow) const GRANT_END_USAGE: &str =
    "epr flow grant-end <grant-cid> --why <one line> [--json] \
    (take back one grant, by the CID its record or its commitment has, on whichever device you are. A \
    landing grant ends for good. Of a carry grant, only the verdict of a run that had exited before still \
    counts. A CID that is not known here is recorded with a warning; exit 0, 3 and 2 as for halt)";

/// The kind of the event that gives one device leave to land.
pub(super) const LANDING_GRANT: &str = "landing-grant";

const HALTED: u8 = 3;
const NOT_SENT: u8 = 3;
const UNKNOWN: u8 = 1;
const WHY_MAX: usize = 500;
const TYPED: usize = 8;
/// How long `epr peer serve` has to answer a request. Its tick can wait for probes of 5 s each.
const ACCEPT_WAIT: Duration = Duration::from_secs(20);

const NO_ROSTER: &str =
    "this workspace stands on no roster, so it cannot say which devices to hear";
const NO_STORE: &str = "this device's head table names no served store, so the log read here may not \
    be the one that holds a stop; this ends when `epr peer serve` has run on this device's checkout";
const NO_LOG: &str = "the flow log this device serves is gone. If there is a copy, put it in \
    that place, never joined to another log. If not, start `epr peer serve`: it begins an empty one and asks the other devices for their records";
const NO_POLICY: &str = "the pool policy this device uses cannot be read, or names no \
    `berth.channel.freshness_s`, so it cannot say which devices are silent. `rules.policy` in this device's heads.json names the \
    file `epr peer serve` loaded; put that file right, or restart it with a good one";
const REFUSED_HERE: &str = "a record of its was refused or quarantined here, and `nacks` in this \
    device's heads.json lists it. Look at it, on that device or, if quarantined, in `quarantine` \
    beside heads.json. A refused one clears by itself when this device's rules admit it and \
    `epr peer serve` next folds from that device. One that device no longer offers, or a \
    quarantined one this epr can read by now, stays until a person at this device acts. The record \
    itself may not be offered again, so first ask at that device whether it was a stop. If it was, or \
    nobody can say, record your own with `epr flow halt`. If it was not, run `epr flow accept-doubt` \
    with that device. While that device still offers the record, that helps only until this device \
    next hears from it: then the doubt is back";
const NOT_FOLDED: &str = "this device may lack a record of its: it has not yet said that the \
    last root folded here is its latest. (1) Turn that device on and let both hear each other, with \
    `epr peer serve` running on both: this ends it, usually within a minute. (2) If it is on and \
    this stays, put right which of these is so: part of its event list cannot be read here (see \
    `folds` in `epr peer status`), its epr is too old to answer, its roster does not \
    admit this device, it cannot project its log (`epr peer status` there says NOT PROJECTING), or \
    this device cannot open a connection to it. (3) If it is lost or will be away for long, take it off the roster; its own stops \
    here still count. (4) If it stays admitted and cannot come back soon, ask its user whether it \
    pulled a stop. If yes, or if nobody knows, run `epr flow halt` here. If it did not, run \
    `epr flow accept-doubt` with that device, while `epr peer serve` runs here. That accepts only what \
    was heard so far: its next new root brings the doubt back";
const OLD_SERVE: &str = "the `epr peer serve` that wrote this device's head table is older than this \
    epr and does not say which devices have confirmed what is folded here. Restart `epr peer serve` \
    with this epr; it takes about a minute";
const NEVER_WHOLE: &str =
    "this device's flow log holds records of its, and no whole fold of it is on \
    record, so some may be missing. This ends when that device is on, this one reaches it and \
    `epr peer serve` completes a fold, or when the roster no longer admits that device";
const NOT_COVERED: &str = "this device's flow log does not hold what its last fold from that \
    device recorded. Restart `epr peer serve`: it lists that device's records again, which needs that \
    device on and reached. If `epr peer status` shows a fold from it since then and this stays, a \
    record of that device's is in the log twice, as when two logs were joined: a person must stop `epr peer serve`, take the second copy out of the log and start it again. If this answer then says that this \
    device's own log lost records, follow that";
const OWN_LOG_LOST: &str = "this device's flow log does not hold what this device announced from \
    it, so a stop recorded here may be lost. A person at this device must act, in this order: stop \
    `epr peer serve`; if there is a copy of the lost log, put it in place of this one, never joined to it; record again with `epr flow halt` any \
    stop the log in place lacks; remove `own_log` from heads.json; start `epr peer serve`. Left \
    alone, this check stops seeing the loss after 1,024 more announced roots, and the stop is still \
    lost";
const OWN_LOG_UNSAID: &str = "this device has announced records, and its head table does not say \
    from which flow log, so a stop recorded here may be lost; this ends when `epr peer serve` next \
    announces";

/// A stop that no unhalt names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Halt {
    /// The CID its own device gave it, which is what an unhalt names.
    pub cid: String,
    /// The device it was folded from; `None` when it was recorded here.
    pub device: Option<String>,
    pub why: String,
    /// When its device says it was recorded.
    pub at: Option<String>,
    /// A device whose unhalt names it and does not count yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lift_not_counted: Option<String>,
}

impl Halt {
    /// Why it stands although an unhalt names it, and what ends that.
    pub(super) fn why_not_lifted(&self) -> Option<String> {
        self.lift_not_counted.as_ref().map(|device| {
            format!(
                "an unhalt from {device} names it and does not count yet: the roster does not admit \
                 {device}, or this device has not folded whole what {device} announced with it. It \
                 counts when neither is so, or lift the stop here with `epr flow unhalt`"
            )
        })
    }
}

/// An admitted device whose last fold is not fresh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct NotHeard {
    pub device: String,
    /// When a head of its was last folded here; `None` when none ever was.
    pub since: Option<String>,
}

/// Why this device cannot say that no halt stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Unknown {
    /// The device whose records are in doubt; `None` for this one's own.
    pub device: Option<String>,
    pub cause: &'static str,
}

/// How far this device's view of the others, and of its own log, can be trusted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct View {
    pub unknown: Vec<Unknown>,
    pub not_heard: Vec<NotHeard>,
    /// The devices in the head table that the roster does not admit. They block nothing.
    pub not_admitted: Vec<String>,
    /// The devices whose doubt a person accepted here. They block nothing, and what they said while in
    /// doubt may be missing.
    pub accepted: Vec<String>,
}

impl View {
    /// The head table changed while the log was read, so the two do not speak of one moment.
    pub(super) fn moved(&mut self) {
        self.unknown.push(Unknown {
            device: None,
            cause: "a head was heard or folded while this was read; ask again",
        });
    }
}

pub(super) fn named(device: Option<&str>) -> &str {
    device.unwrap_or("this device")
}

/// Every halt in `records` that no unhalt names.
///
/// Whatever names the measure and the kind `halt` halts, however malformed. An unhalt counts only
/// with exactly one measure and one kind, and only when it is this device's own, or came from one of
/// the `admitted` devices and lies inside the whole fold that `heads` records of it. `heads` may
/// still hold a device that the roster dropped, so it cannot say who is admitted. `log` is
/// `records`, indexed.
pub(crate) fn standing(
    records: &[(u64, Cid, FlowRecord)],
    log: &LeaseStore,
    heads: &HeadTable,
    admitted: &[&str],
) -> Vec<Halt> {
    let mut halts = BTreeMap::new();
    let mut lifted = BTreeSet::new();
    let mut not_counted = BTreeMap::new();
    for (offset, cid, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        let values = |prefix| -> Vec<&str> {
            slots(event)
                .filter_map(|slot| slot.strip_prefix(prefix))
                .collect()
        };
        let measures = values(MEASURE_SLOT_PREFIX);
        if !measures.contains(&LANDING_MEASURE) {
            continue;
        }
        let kinds = values(REASON_SLOT_PREFIX);
        if kinds.contains(&"halt") {
            let cid = original_cid(cid, event);
            halts.entry(cid).or_insert_with(|| halt(&cid, event));
        } else if measures.len() == 1 && kinds == ["unhalt"] {
            match via_device(event) {
                Some(device)
                    if !admitted.contains(&device)
                        || whole_until(log, heads, device).is_none_or(|end| *offset >= end) =>
                {
                    not_counted.insert(event.resource, device);
                }
                _ => {
                    lifted.insert(event.resource);
                }
            }
        }
    }
    halts.retain(|cid, _| !lifted.contains(cid));
    for (cid, halt) in &mut halts {
        halt.lift_not_counted = not_counted.get(cid).map(ToString::to_string);
    }
    halts.into_values().collect()
}

/// Where in the log the last whole fold of `device` ends, when the log still agrees with it.
fn whole_until(log: &LeaseStore, heads: &HeadTable, device: &str) -> Option<u64> {
    let head = heads.devices.get(device)?;
    let end = head.coverage?.log_offset;
    is_covered(log.fold_coverage(device, head)).then_some(end)
}

/// Whether the log holds what the fold recorded. Incomplete only means that more has arrived since.
fn is_covered(coverage: FoldCoverageState) -> bool {
    matches!(
        coverage,
        FoldCoverageState::Complete | FoldCoverageState::Incomplete
    )
}

fn halt(cid: &Cid, event: &FlowEvent) -> Halt {
    let env = event_env(event);
    Halt {
        cid: cid.to_string(),
        device: via_device(event).map(str::to_string),
        why: env
            .get("why")
            .map_or_else(|| "no reason given".into(), |why| printable(why)),
        at: env
            .get("at")
            .and_then(|raw| intend::unix_slot_ms(raw))
            .and_then(rfc3339_ms),
        lift_not_counted: None,
    }
}

/// Another device's text, as it may be printed at a terminal.
fn printable(text: &str) -> String {
    let kept = text.chars().filter(|c| !c.is_control());
    kept.take(WHY_MAX).collect()
}

fn rfc3339_ms(ms: u64) -> Option<String> {
    DateTime::<Utc>::from_timestamp_millis(i64::try_from(ms).ok()?)
        .map(|at| at.to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// What `heads` and `log` leave in doubt about `others`, the devices admitted beside this one, and
/// about this device's own records. `log` must be read after `heads`.
pub(crate) fn view(
    log: &LeaseStore,
    heads: &HeadTable,
    others: &[&str],
    now_ms: u64,
    freshness_s: Option<u64>,
) -> View {
    let mut view = View::default();
    if heads.store.is_none() {
        view.unknown.push(Unknown {
            device: None,
            cause: NO_STORE,
        });
    }
    if freshness_s.is_none() {
        view.unknown.push(Unknown {
            device: None,
            cause: NO_POLICY,
        });
    }
    // An unreadable budget vouches for nobody.
    let fresh_ms = freshness_s.unwrap_or(0).saturating_mul(1000);
    for &device in others {
        let head = heads.devices.get(device);
        let since = head.map(|head| head.folded_at);
        let fresh = since
            .and_then(|at| now_ms.checked_sub(at))
            .is_some_and(|age| age <= fresh_ms);
        if !fresh {
            view.not_heard.push(NotHeard {
                device: device.to_string(),
                since: since.and_then(rfc3339_ms),
            });
        }
        if let Some(cause) = unreadable(log, heads, device) {
            view.unknown.push(Unknown {
                device: Some(device.to_string()),
                cause,
            });
        }
    }
    if !log.holds_own(heads) {
        view.unknown.push(Unknown {
            device: None,
            cause: if heads.own_log.is_empty() {
                OWN_LOG_UNSAID
            } else {
                OWN_LOG_LOST
            },
        });
    }
    let in_table = heads.devices.keys().chain(heads.channel.advertised.keys());
    let in_table: BTreeSet<_> = in_table.chain(heads.nacks.keys()).collect();
    view.not_admitted = in_table
        .into_iter()
        .filter(|device| !others.contains(&device.as_str()))
        .cloned()
        .collect();
    view
}

/// Why something `device` sent, or announced, is known not to be readable here.
fn unreadable(log: &LeaseStore, heads: &HeadTable, device: &str) -> Option<&'static str> {
    // `unrelated` holds only valid station records. Their one measure is the station's, so none can
    // be a stop, which names the landing measure.
    let doubt = heads.in_doubt(device);
    if doubt.has_records() {
        return Some(REFUSED_HERE);
    }
    if heads.channel.unsettled.is_none() {
        return Some(OLD_SERVE);
    }
    // The mark and no number: a number cannot say which root is in doubt.
    if doubt.unsettled {
        return Some(NOT_FOLDED);
    }
    not_whole(log, heads, device)
}

/// Why the log does not hold what was folded from `device`. No person can accept that.
fn not_whole(log: &LeaseStore, heads: &HeadTable, device: &str) -> Option<&'static str> {
    match heads.devices.get(device) {
        // Neither heard nor held is silence.
        None => log.holds_from(device).then_some(NEVER_WHOLE),
        Some(head) => (!is_covered(log.fold_coverage(device, head))).then_some(NOT_COVERED),
    }
}

/// The stops that stand and what is in doubt, by the head table in `fold` and `log`, which was read
/// after it from the store that table names. `indexed` is `log`, indexed. `now` is the one time the
/// whole answer is given for.
pub(super) fn reading(
    fold: &DeviceFold,
    log: &FlowRecordPrefix,
    indexed: &LeaseStore,
    now: DateTime<Utc>,
) -> (Vec<Halt>, View) {
    let none = HeadTable::default();
    let heads = fold.heads.as_ref().unwrap_or(&none);
    let others = fold.others();
    // A clock before 1970 hears nobody.
    let now_ms = u64::try_from(now.timestamp_millis()).unwrap_or(0);
    let mut view = view(indexed, heads, &others, now_ms, fold.freshness_s);
    view.accepted = heads.channel.accepted.keys().cloned().collect();
    if log_is_gone(heads) {
        view.unknown.push(Unknown {
            device: None,
            cause: NO_LOG,
        });
    }
    if fold.me.is_none() {
        // Without a roster no device can be said to be off it.
        view.not_admitted.clear();
        view.unknown.push(Unknown {
            device: None,
            cause: NO_ROSTER,
        });
    }
    (standing(&log.records, indexed, heads, &others), view)
}

fn log_is_gone(heads: &HeadTable) -> bool {
    let store = heads.store.as_ref();
    store.is_some_and(|store| !store.log.is_file())
}

/// The flow log at `root` as it stands on disk, envelopes and all, since offsets and positions count
/// every record. Creates nothing and advances no cache. An absent log is an empty one.
pub(super) fn read_log(root: &Path) -> FlowResult<FlowRecordPrefix> {
    let mut log = FlowRecordPrefix {
        end_offset: 0,
        records: Vec::new(),
    };
    read_on(root, &mut log)?;
    Ok(log)
}

/// Add to `log` what was written to the flow log at `root` since it was read.
pub(super) fn read_on(root: &Path, log: &mut FlowRecordPrefix) -> FlowResult<()> {
    let path = plane::flows_path(root)?;
    match since(&path, log.end_offset) {
        Ok(text) => add(log, &text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(FlowError::Read { path, source }),
    }
}

/// [`read_on`] for a caller that holds the exclusive lock of the flow log at `root` on `held`. Every
/// other reader here opens the log again and waits for its lock, so that caller would wait for
/// itself. Refuses when `held` is no longer the file at that path: its lock then keeps nobody out.
pub(super) fn read_on_held(root: &Path, held: &File, log: &mut FlowRecordPrefix) -> FlowResult<()> {
    use std::os::unix::fs::MetadataExt as _;
    let path = plane::flows_path(root)?;
    let text = (|| {
        let (ours, there) = (held.metadata()?, std::fs::metadata(&path)?);
        if (ours.dev(), ours.ino()) != (there.dev(), there.ino()) {
            return Err(std::io::Error::other(
                "the flow log was replaced after its lock was taken",
            ));
        }
        text_between(held, log.end_offset, ours.len())
    })();
    match text {
        Ok(text) => add(log, &text),
        Err(source) => Err(FlowError::Read { path, source }),
    }
}

/// Add to `log` the whole lines of `text`, which follow it in the file.
fn add(log: &mut FlowRecordPrefix, text: &str) -> FlowResult<()> {
    let mut starts = Vec::new();
    for line in text.split_inclusive('\n') {
        if !line.trim().is_empty() {
            starts.push(log.end_offset);
        }
        let length = u64::try_from(line.len()).unwrap_or(u64::MAX);
        log.end_offset = log.end_offset.saturating_add(length);
    }
    log.records.extend(
        starts
            .into_iter()
            .zip(decode_for_crossing(text)?)
            .map(|(start, (cid, record))| (start, cid, record)),
    );
    Ok(())
}

/// The text of the file at `path` from `start` to its end. A writer holds the file's lock for its
/// whole batch, so an end taken under the shared lock is never inside a line.
fn since(path: &Path, start: u64) -> std::io::Result<String> {
    let file = File::open(path)?;
    file.lock_shared()?;
    let end = file.metadata()?.len();
    file.unlock()?;
    text_between(&file, start, end)
}

fn text_between(mut file: &File, start: u64, end: u64) -> std::io::Result<String> {
    let length = end
        .checked_sub(start)
        .ok_or_else(|| std::io::Error::other("the flow log was cut short while it was read"))?;
    file.seek(SeekFrom::Start(start))?;
    let mut text = String::new();
    file.take(length).read_to_string(&mut text)?;
    Ok(text)
}

pub(crate) fn indexed(log: &FlowRecordPrefix) -> LeaseStore {
    LeaseStore::from_records_with_offsets(log.end_offset, log.records.iter().cloned())
}

/// The head this device first announced with `record` in it.
fn first_announced(log: &LeaseStore, heads: &HeadTable, record: &str) -> Option<u64> {
    let index = log
        .events()
        .iter()
        .position(|cid| cid.to_string() == record)?;
    heads
        .own_log
        .iter()
        .find(|logged| {
            usize::try_from(logged.events).is_ok_and(|events| events > index) && log.counted(logged)
        })
        .map(|logged| logged.seq)
}

/// Where a record of this device's stands with one other device.
#[derive(Debug, Serialize)]
struct Reception {
    device: String,
    /// `folded`, `refused`, `waiting` or `unknown`, by the last head folded from it. `unknown`: it
    /// folded the record's head and refused more than its list names, so the record may be one.
    state: &'static str,
}

fn receptions(
    log: &LeaseStore,
    heads: &HeadTable,
    fold: &DeviceFold,
    record: &str,
) -> Vec<Reception> {
    fold.others()
        .into_iter()
        .map(|device| Reception {
            device: device.to_string(),
            state: reception(log, heads, fold.me.as_deref(), record, device),
        })
        .collect()
}

/// Where `record`, one of `me`'s, stands with `device`: [`Reception::state`].
fn reception(
    log: &LeaseStore,
    heads: &HeadTable,
    me: Option<&str>,
    record: &str,
    device: &str,
) -> &'static str {
    let (Some(head), Some(me)) = (heads.devices.get(device), me) else {
        return "waiting";
    };
    let announced = first_announced(log, heads, record);
    let acked = head.folded.get(me).copied();
    if head.nack.contains(record) {
        "refused"
    } else if announced.is_none() || acked < announced {
        "waiting"
    } else if head.nack.overflowed() {
        "unknown"
    } else {
        "folded"
    }
}

/// What `halt` and `unhalt` answer once their record is written.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Recorded {
    kind: &'static str,
    /// The new record's CID.
    cid: String,
    /// Whether `epr peer serve` took it into a head it signed to announce, and some other device may
    /// take it. Whether one has is in `devices`.
    sent: bool,
    /// Why it is not sent.
    not_sent: Option<String>,
    devices: Vec<Reception>,
    not_heard: Vec<NotHeard>,
}

impl Recorded {
    fn answer(&self, json: bool) -> FlowResult<ExitCode> {
        if json {
            println!("{}", serde_json::to_string_pretty(self)?);
        } else {
            println!("{}", self.text());
        }
        Ok(if self.sent {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(NOT_SENT)
        })
    }

    fn text(&self) -> String {
        let mut lines = vec![
            format!("{} recorded here: {}", self.kind, self.cid),
            match &self.not_sent {
                None => {
                    "`epr peer serve` took it into a head it signed to announce; the devices that \
                         hold it read `folded`"
                        .into()
                }
                Some(why) => format!("NOT SENT: {why}"),
            },
        ];
        for device in &self.devices {
            lines.push(format!("  {}  {}", device.device, device.state));
            if device.state == "waiting" {
                let later = match self.kind {
                    "halt" => "`epr flow halts` shows later whether it took or refused the record",
                    "unhalt" => {
                        "`epr flow halts` on that device shows whether the stop still stands there"
                    }
                    _ => "until it holds the record, a landing or a carried run there may still use the grant",
                };
                lines.push(format!("    it has not answered yet; {later}"));
            }
        }
        for silent in &self.not_heard {
            lines.push(format!(
                "not heard: {} (last folded {}); this record takes effect there when it next hears \
                 this device",
                silent.device,
                silent.since.as_deref().unwrap_or("never")
            ));
        }
        lines.join("\n")
    }
}

pub(super) fn print_not_heard(devices: &[NotHeard]) {
    for silent in devices {
        println!(
            "not heard: {} (last folded {}); a stop it holds is not known here yet",
            silent.device,
            silent.since.as_deref().unwrap_or("never")
        );
    }
}

pub(super) fn print_not_admitted(devices: &[String]) {
    for device in devices {
        println!(
            "not admitted: {device} is in this device's head table and the roster does not admit it; \
             a stop it holds that was never folded here is not known"
        );
    }
}

/// This device's fold, when its head table names a served store that a record would reach.
fn served(root: &Path) -> FlowResult<DeviceFold> {
    let fold = read_fold(root)?;
    if fold
        .heads
        .as_ref()
        .is_none_or(|table| table.store.is_none())
    {
        return Err(FlowError::Unavailable(
            "nothing was recorded: this device's head table names no served store, so no other \
             device would read the record; run `epr peer serve` once on this device's checkout"
                .into(),
        ));
    }
    intend::served_store_guard(&fold.root)?;
    Ok(fold)
}

fn checked_why(raw: &str) -> FlowResult<&str> {
    let count = raw.chars().count();
    if raw.trim().is_empty() || count > WHY_MAX || raw.chars().any(char::is_control) {
        return Err(FlowError::InvalidArguments(format!(
            "--why needs one line of 1 to {WHY_MAX} characters with no control characters"
        )));
    }
    Ok(raw)
}

/// Append one stop, lift or grant end to the store `fold` serves; `on` is what the last two name.
fn append(fold: &DeviceFold, kind: &'static str, on: Option<Cid>, why: &str) -> FlowResult<Cid> {
    append_with(fold, kind, on, why, Vec::new())
}

/// [`append`], with the slots `more` in the record. A [`DOUBT_ASKED`] stays on this device.
fn append_with(
    fold: &DeviceFold,
    kind: &'static str,
    on: Option<Cid>,
    why: &str,
    more: Vec<String>,
) -> FlowResult<Cid> {
    let root = fold.root.as_path();
    let receiver = repository_agent(root)?;
    let scope = repository_scope(root)?;
    let author =
        head_commit_provenance(root).map_or_else(|| receiver.0.clone(), |(author, _)| author);
    let session = resolve_session(None);
    let attribution = resolve_attribution(root, None, session.as_deref(), &author);
    let provider = attribution.provider(&author);
    // The unit is decoration. A registry that cannot be read must not refuse a stop.
    let registry = default_measures(root);
    let unit = Registry::open(&registry)
        .ok()
        .zip(MeasureRef::parse(LANDING_MEASURE, &registry).ok())
        .and_then(|(registry, measure)| registry.declared_unit(&measure));

    let mut store = LocalFlowStore::open(root)?.transaction()?;
    // `device`, `dseq` and `at` keep two halts with the same words apart, on one device or on two, so
    // that no unhalt names both.
    let dseq = next_dseq(&store.records()?);
    let own = fold.heads.as_ref().and_then(|heads| heads.own.as_ref());
    let device = fold.me.as_ref().or(own.map(|head| &head.device));
    let env = [
        ("at".to_string(), intend::unix_seconds_millis()),
        ("dseq".to_string(), dseq.to_string()),
        ("why".to_string(), why.to_string()),
    ];
    let mut event = event_record(
        kind,
        ReaVerb::Cite,
        on.unwrap_or(scope),
        Vec::new(),
        env.into_iter()
            .chain(device.map(|device| ("device".to_string(), device.clone()))),
        &EventCommon {
            provider: &provider,
            receiver: &receiver,
            scope: &scope,
            occurred_at: &Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            unit_slot: unit.as_deref(),
            attribution: &attribution,
        },
    );
    if let FlowRecord::Event(event) = &mut event {
        event.classified_as.extend(more);
    }
    if kind == DOUBT_ASKED {
        Ok(store.append(without_measure(event))?)
    } else {
        append_crossing(&mut store, event)
    }
}

/// `record` as one that no policy, of whatever epr, lets cross: what crosses names one measure. No
/// reader of the landing measure reads it either.
fn without_measure(mut record: FlowRecord) -> FlowRecord {
    if let FlowRecord::Event(event) = &mut record {
        let slots = &mut event.classified_as;
        slots.retain(|slot| !slot.starts_with(MEASURE_SLOT_PREFIX));
    }
    record
}

/// Append a stop, a lift or a grant end only when it crosses whatever the policy says. One that
/// stayed here would count on this device and no other.
fn append_crossing(store: &mut impl FlowStore, record: FlowRecord) -> FlowResult<Cid> {
    let no_policy = CrossingAllowList::new(
        std::iter::empty::<(String, Vec<String>)>(),
        &ShapeRegistry::none(),
    );
    if !matches!(&record, FlowRecord::Event(event) if no_policy.admits(event)) {
        return Err(FlowError::Unavailable(
            "nothing was recorded: the record would not cross to your other devices".into(),
        ));
    }
    Ok(store.append(record)?)
}

/// Wait until this device has announced `record`, or say why it is not on its way to the others.
/// The record is written by now, so every failure here is a reason and never an error.
fn send(root: &Path, record: &str) -> Result<(), String> {
    let table = || {
        read_fold(root)
            .map_err(|error| error.to_string())?
            .heads
            .ok_or_else(|| "the peer head table cannot be read".to_string())
    };
    let log = || {
        read_log(root)
            .map(|log| indexed(&log))
            .map_err(|error| error.to_string())
    };
    let Some(loaded) = table()?.rules else {
        return Err("`epr peer serve` has not recorded the rules it loaded".into());
    };
    let rules = Rules::from_policy_file(&loaded.policy, &shape_registry())
        .map_err(|error| format!("the policy `epr peer serve` loaded cannot be read: {error}"))?;
    if rules.digest().as_str() != loaded.digest.as_str() {
        return Err(format!(
            "the running `epr peer serve` holds other rules than this epr reads from {}, so it may \
             withhold the record; restart it with this epr",
            loaded.policy.display()
        ));
    }
    let position = log()?
        .events()
        .iter()
        .position(|cid| cid.to_string() == record)
        .ok_or("the record cannot be found in the served log")?;
    let wait = rules.scope().confirm_wait_s();
    let deadline = Instant::now() + Duration::from_secs(wait);
    loop {
        let heads = table()?;
        let reached = heads.own_log.last().is_some_and(|logged| {
            usize::try_from(logged.events).is_ok_and(|events| events > position)
        });
        // The log is read again only when an announcement could cover the record.
        if reached && first_announced(&log()?, &heads, record).is_some() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "`epr peer serve` did not announce it within {wait} s; if it is not running, start \
                 it"
            ));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Send the record just written, and say how each other device stands.
fn recorded(root: &Path, kind: &'static str, cid: &Cid) -> Recorded {
    let cid = cid.to_string();
    let mut not_sent = send(root, &cid).err();
    let mut devices = Vec::new();
    let mut not_heard = Vec::new();
    let fold = DeviceFold::read(root);
    match (&fold.heads, read_log(root)) {
        (Some(heads), Ok(log)) => {
            let log = indexed(&log);
            not_heard = view(&log, heads, &fold.others(), unix_ms(), fold.freshness_s).not_heard;
            devices = receptions(&log, heads, &fold, &cid);
            if let Some(why) = nobody_takes_it(fold.me.as_deref(), &devices, &not_heard) {
                not_sent.get_or_insert_with(|| why.into());
            }
        }
        _ => {
            not_sent.get_or_insert_with(|| "the head table or log cannot be read".into());
        }
    }
    Recorded {
        kind,
        cid,
        sent: not_sent.is_none(),
        not_sent,
        devices,
        not_heard,
    }
}

/// Why an announced record still reaches no other device, as far as this one can tell. Whether one
/// refuses it cannot be known yet: `epr flow halts` shows that once the device has answered.
fn nobody_takes_it(
    me: Option<&str>,
    devices: &[Reception],
    not_heard: &[NotHeard],
) -> Option<&'static str> {
    if me.is_none() {
        Some(
            "this device stands on no roster it can read, so no other device is known to accept its \
             records",
        )
    } else if devices.is_empty() {
        Some("the roster admits no other device of yours, so there is none to send it to")
    } else if not_heard.len() == devices.len() {
        Some(
            "this device has not heard any of your other devices of late, so it may be cut off; the \
             record takes effect on each when that device next hears this one",
        )
    } else {
        None
    }
}

fn usage_error(message: &str, usage: &str) -> FlowError {
    FlowError::InvalidArguments(format!("{message}\nusage: {usage}"))
}

/// `epr flow halt`.
pub(in crate::flow) fn run_halt(args: &[String]) -> FlowResult<ExitCode> {
    let (global, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("usage: {HALT_USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let [flag, why] = rest.as_slice() else {
        return Err(usage_error("halt needs --why and nothing else", HALT_USAGE));
    };
    if flag != "--why" {
        return Err(usage_error("halt needs --why and nothing else", HALT_USAGE));
    }
    let why = checked_why(why)?;
    let fold = served(&global.root)?;
    let cid = append(&fold, "halt", None, why)?;
    recorded(&fold.root, "halt", &cid).answer(global.json)
}

/// Show `shown` at the terminal, and go on only when the last characters of `id` are typed there.
/// `called` is what `id` is, and `act` the act and what did not happen without it.
fn ask_a_person(shown: &str, called: &str, id: &str, act: [&str; 2]) -> FlowResult<()> {
    let [act, done] = act;
    if !std::io::stdin().is_terminal() {
        return Err(FlowError::InvalidArguments(format!(
            "nothing was {done}: this asks at a terminal, and stdin is not one"
        )));
    }
    let code = &id[id.len().saturating_sub(TYPED)..];
    eprintln!("{shown}");
    eprintln!("This asks for a person. It does not prove that one answered.");
    eprint!("Type the last {TYPED} characters of {called} ({code}) to {act}: ");
    let mut typed = String::new();
    std::io::stdin().lock().read_line(&mut typed)?;
    if typed.trim() != code {
        return Err(FlowError::InvalidArguments(format!(
            "nothing was {done}: the typed characters are not the last of {called}"
        )));
    }
    Ok(())
}

/// `epr flow unhalt`.
pub(in crate::flow) fn run_unhalt(args: &[String]) -> FlowResult<ExitCode> {
    let (global, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("usage: {UNHALT_USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let [target, flag, why] = rest.as_slice() else {
        return Err(usage_error("unhalt needs one CID and --why", UNHALT_USAGE));
    };
    if flag != "--why" {
        return Err(usage_error("unhalt needs one CID and --why", UNHALT_USAGE));
    }
    let why = checked_why(why)?;
    let fold = served(&global.root)?;
    let log = read_log(&fold.root)?;
    let Some(halt) = reading(&fold, &log, &indexed(&log), Utc::now())
        .0
        .into_iter()
        .find(|halt| halt.cid == *target)
    else {
        return Err(FlowError::InvalidArguments(format!(
            "no halt that stands here has the CID `{target}`; `epr flow halts` prints each one's \
             whole CID, as its own device recorded it"
        )));
    };
    let cid = halt.cid.parse::<Cid>().map_err(|_| {
        FlowError::InvalidArguments(format!("`{target}` is not a content identifier"))
    })?;
    let shown = line(&halt) + "\nLifting it lets peer landing go on once no other stop stands.";
    ask_a_person(&shown, "its CID", &halt.cid, ["lift it", "lifted"])?;
    let cid = append(&fold, "unhalt", Some(cid), why)?;
    recorded(&fold.root, "unhalt", &cid).answer(global.json)
}

/// What a person reads before they accept `shown`. `reasons` says why records were quarantined, by
/// CID, and `file` is where that stands.
fn doubt_text(shown: &ShownDoubt, reasons: &BTreeMap<String, String>, file: &Path) -> String {
    let ShownDoubt { device, doubt, .. } = shown;
    let mut lines = vec![format!("in doubt: {device}")];
    if doubt.unsettled {
        lines.push(format!(
            "  it has not said that the last root folded here is its latest, so records of its may be \
             missing here; that root is {}",
            doubt
                .root
                .as_ref()
                .map_or_else(|| "none".into(), ToString::to_string)
        ));
    }
    if let Some(root) = &doubt.another_root {
        lines.push(format!(
            "  it announced a state that this device does not have, so what is new there is missing \
             here; the root of that state is {root}"
        ));
    }
    if doubt.parts_unread {
        lines.push(
            "  parts of its event list may not have been read here, because an older epr took it in, so \
             records of its may be missing here; accepting this does not make them read, and they are \
             still read when that device is next heard"
                .into(),
        );
    }
    for (how, cids) in [
        ("refused", &doubt.refused),
        ("quarantined", &doubt.quarantined),
    ] {
        for cid in cids {
            lines.push(format!("  a record of its was {how} here: {cid}"));
            if how == "quarantined" {
                lines.push(reasons.get(cid).map_or_else(
                    || format!("    its reason is not on record in {}", file.display()),
                    |reason| format!("    because {}", printable(reason)),
                ));
            }
        }
    }
    lines.push(
        "What is missing may be a stop, a red gate or the end of a permission. Ask at that device \
         whether it pulled a stop, whether a gate was red there and whether it took a permission back. \
         If one of these is so, or if nobody knows, do not go on: run `epr flow halt` here instead.\n\
         Accepting this takes away what is listed here and nothing heard later. It lifts no stop. A \
         landing after it does not know of a red gate or an ended permission that is missing here."
            .into(),
    );
    lines.join("\n")
}

/// The id whose last characters a person types to accept `shown`. It is another one for each doubt
/// and for each new reason, so no line prepared for one answers the next.
fn doubt_id(shown: &ShownDoubt) -> FlowResult<String> {
    Ok(BlobCid::compute_bytes(&serde_json::to_vec(shown)?).to_string())
}

fn peer_dir() -> FlowResult<PathBuf> {
    crate::peer::peer_dir()
        .map_err(|error| FlowError::Unavailable(format!("this device's peer directory: {error}")))
}

/// What the running `epr peer serve` made of a request.
enum Took {
    /// With the CID of the record of it.
    Accepted(String),
    /// Nothing was changed, and why.
    Refused(String),
    /// It took the request and gave no answer.
    Unanswered,
}

/// Leave `request` for `epr peer serve` and wait for its answer. What it has not taken by then is
/// taken back, so that nothing is applied later unseen.
fn ask_serve(peer_dir: &Path, request: &AcceptRequest) -> FlowResult<Took> {
    let queue = accept_queue_dir(peer_dir);
    ensure_queue_dir(&queue)?;
    let name = FetchRequest::fresh_nonce();
    let (asked, done) = (
        fetch_request_path(&queue, &name),
        fetch_done_path(&queue, &name),
    );
    write_queue_file(&asked, request)?;
    let mut deadline = Instant::now() + ACCEPT_WAIT;
    let mut taken = false;
    loop {
        let answer = read_queue_file(&done)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<AcceptAnswer>(&bytes).ok());
        if let Some(answer) = answer {
            // Pruned by `epr peer serve` if it stays.
            let _ = std::fs::remove_file(&done);
            return Ok(match (answer.accepted, answer.refused) {
                (Some(event), None) => Took::Accepted(event),
                (_, why) => Took::Refused(why.unwrap_or_else(|| "no reason was given".into())),
            });
        }
        if Instant::now() >= deadline {
            if taken {
                return Ok(Took::Unanswered);
            }
            if std::fs::remove_file(&asked).is_ok() {
                return Ok(Took::Refused(format!(
                    "`epr peer serve` did not take the request within {} s, and it was taken back. \
                     Start `epr peer serve` with this epr and ask again",
                    ACCEPT_WAIT.as_secs()
                )));
            }
            // It was taken just now.
            taken = true;
            deadline = Instant::now() + ACCEPT_WAIT;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// What `accept-doubt` answers when the doubt is accepted.
#[derive(Debug, Serialize)]
struct Accepted<'a> {
    #[serde(flatten)]
    shown: &'a ShownDoubt,
    /// The record of it in this device's own log, and the one that asked for it.
    cid: String,
    asked: &'a str,
}

/// `epr flow accept-doubt`.
pub(in crate::flow) fn run_accept_doubt(args: &[String]) -> FlowResult<ExitCode> {
    let (global, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("usage: {ACCEPT_DOUBT_USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let usage = || {
        usage_error(
            "accept-doubt needs one device and --why",
            ACCEPT_DOUBT_USAGE,
        )
    };
    let [device, flag, why] = rest.as_slice() else {
        return Err(usage());
    };
    if flag != "--why" {
        return Err(usage());
    }
    let why = checked_why(why)?;
    let not_accepted =
        |cause: &str| FlowError::Unavailable(format!("nothing was accepted: {cause}"));
    let fold = read_fold(&global.root)?;
    let heads = fold.heads.clone().unwrap_or_default();
    if fold.me.is_none() {
        return Err(not_accepted(NO_ROSTER));
    }
    if log_is_gone(&heads) {
        return Err(not_accepted(NO_LOG));
    }
    if !fold.others().contains(&device.as_str()) {
        return Err(not_accepted(
            "the roster admits no other device with that did; `epr flow halts` prints the whole did of \
             each device in doubt",
        ));
    }
    // One reading of the table: what is heard from now on is not what is shown.
    let shown = heads.shown_doubt(device);
    let Some(shown) = shown.filter(|_| heads.channel.unsettled.is_some()) else {
        return Err(not_accepted(OLD_SERVE));
    };
    let log = indexed(&read_log(&fold.root)?);
    if let Some(cause) = not_whole(&log, &heads, device) {
        return Err(not_accepted(cause));
    }
    if !shown.doubt.unsettled && !shown.doubt.has_records() {
        return Err(not_accepted("nothing is in doubt about that device"));
    }
    let store = served(&global.root)?;
    let peer_dir = peer_dir()?;
    ask_a_person(
        &doubt_text(
            &shown,
            &quarantine_reasons(&peer_dir, device),
            &quarantine_file(&peer_dir, device),
        ),
        "the digest of what is shown here",
        &doubt_id(&shown)?,
        ["accept this", "accepted"],
    )?;
    // Before the request, which `epr peer serve` applies only when it finds this record.
    let event = append_with(&store, DOUBT_ASKED, None, why, shown.slots())?.to_string();
    let request = AcceptRequest { shown, event };
    let (shown, asked) = (&request.shown, request.event.as_str());
    let cid = match ask_serve(&peer_dir, &request)? {
        Took::Accepted(cid) => cid,
        Took::Refused(why) => {
            return Err(not_accepted(&format!(
                "{why}. That you asked is recorded here as {asked}, and `epr flow halts` says what is \
                 in doubt now"
            )));
        }
        Took::Unanswered => {
            eprintln!(
                "`epr peer serve` took the request and did not answer; `epr flow halts` says whether \
                 the doubt is gone. That you asked is recorded here as {asked}"
            );
            return Ok(ExitCode::from(UNKNOWN));
        }
    };
    if global.json {
        let accepted = Accepted { shown, cid, asked };
        println!("{}", serde_json::to_string_pretty(&accepted)?);
    } else {
        println!(
            "accepted, and recorded on this device only: {cid}\nWhat {device} says next can bring the \
             doubt back. `epr flow halts` says how peer landing stands"
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// The CID a grant end must name for the grant that `target` names in `records`: the commitment's as
/// it stands, or the one a landing grant's record had on its own device, also when `target` is the CID
/// of the copy folded here. A carry grant is always named by its commitment.
fn grant_named(records: &[(u64, Cid, FlowRecord)], target: Cid) -> Option<Cid> {
    records.iter().find_map(|(_, cid, record)| {
        let FlowRecord::Event(event) = record else {
            return None;
        };
        let names = |prefix, value| {
            slots(event).any(|slot| {
                slot.strip_prefix(prefix)
                    .is_some_and(|named| named == value)
            })
        };
        if !names(MEASURE_SLOT_PREFIX, LANDING_MEASURE) {
            return None;
        }
        let original = original_cid(cid, event);
        if states_a_carry_grant(event) {
            return [event.resource, original, *cid]
                .contains(&target)
                .then_some(event.resource);
        }
        if !names(REASON_SLOT_PREFIX, LANDING_GRANT) {
            return None;
        }
        if event.resource == target {
            Some(target)
        } else {
            (target == original || target == *cid).then_some(original)
        }
    })
}

/// One carry grant that a revoked clause gave, and whether the other devices are told.
#[derive(Debug, Serialize)]
pub(crate) struct ClauseEnd {
    /// The grant's Commitment.
    grant: String,
    /// The `grant-end`, or why there is none.
    #[serde(flatten)]
    end: EndWritten,
}

#[derive(Debug, Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
enum EndWritten {
    Yes { cid: String, sent: bool },
    No { not_recorded: String },
}

/// End every carry grant that `clause` gave, for the other devices, which never see the clause that
/// revoked it. One that cannot be recorded is said, with what to do: the clause stands on this device.
pub(crate) fn end_grants_of_clause(root: &Path, clause: &str) -> FlowResult<Vec<ClauseEnd>> {
    let grants = commitments_for_clause_in(&read_records(root)?, clause);
    let ends = grants.into_iter().map(|(grant, _)| {
        let written = served(root).and_then(|fold| {
            let on = grant
                .parse()
                .map_err(|_| FlowError::InvalidArguments(grant.clone()))?;
            let cid = append(
                &fold,
                GRANT_END_KIND,
                Some(on),
                "its covenant clause was revoked",
            )?;
            Ok(recorded(&fold.root, GRANT_END_KIND, &cid))
        });
        let end = match written {
            Ok(end) => EndWritten::Yes {
                cid: end.cid,
                sent: end.sent,
            },
            Err(error) => {
                eprintln!(
                    "warning: the clause is revoked on this device only. No other device is told, \
                     because: {error}. `epr flow grant-end {grant} --why …` tells them"
                );
                EndWritten::No {
                    not_recorded: error.to_string(),
                }
            }
        };
        ClauseEnd { grant, end }
    });
    Ok(ends.collect())
}

/// `epr flow grant-end`. It asks for no person: it only takes leave away.
pub(in crate::flow) fn run_grant_end(args: &[String]) -> FlowResult<ExitCode> {
    let (global, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("usage: {GRANT_END_USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let usage = || usage_error("grant-end needs one CID and --why", GRANT_END_USAGE);
    let [target, flag, why] = rest.as_slice() else {
        return Err(usage());
    };
    if flag != "--why" {
        return Err(usage());
    }
    let why = checked_why(why)?;
    let fold = served(&global.root)?;
    let log = read_log(&fold.root)?;
    let refused = |why: &str| FlowError::InvalidArguments(format!("nothing was ended: {why}"));
    let named: Cid = target
        .parse()
        .map_err(|_| refused(&format!("`{target}` is no CID")))?;
    let grant = match grant_named(&log.records, named) {
        Some(grant) => grant,
        None if log
            .records
            .iter()
            .any(|(_, cid, record)| *cid == named && matches!(record, FlowRecord::Event(_))) =>
        {
            return Err(refused(&format!(
                "`{target}` is known here and is the record of no grant. `epr flow halt` stops every \
                 peer landing at once"
            )));
        }
        // A person who takes a grant back may be at a device that has not heard of it yet.
        None => {
            eprintln!(
                "warning: no grant known here has the CID `{target}`. The end is recorded, and takes \
                 effect on each device that knows the grant by it. Every device knows it by the CID of its \
                 commitment, or of its record on the device that gave it. The CID of a copy on another \
                 device is not known everywhere, and a mistyped one ends nothing"
            );
            named
        }
    };
    let cid = append(&fold, GRANT_END_KIND, Some(grant), why)?;
    recorded(&fold.root, GRANT_END_KIND, &cid).answer(global.json)
}

fn line(halt: &Halt) -> String {
    format!(
        "halt {} on {} at {}: {}",
        halt.cid,
        named(halt.device.as_deref()),
        halt.at.as_deref().unwrap_or("an unstated time"),
        halt.why
    ) + &halt
        .why_not_lifted()
        .map(|why| format!("\n  {why}"))
        .unwrap_or_default()
}

/// One standing halt, and how the others stand with it when it was recorded here.
#[derive(Debug, Serialize)]
struct Standing {
    #[serde(flatten)]
    halt: Halt,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    devices: Vec<Reception>,
}

/// One doubt that a person accepted and that nothing the device said has ended since. An unmarked device
/// is not asked, so it can stay here while the device is on.
#[derive(Debug, Serialize)]
struct OnAPersonsWord {
    device: String,
    /// The record of it in this device's own log.
    cid: String,
    /// `None` when the log no longer holds that record.
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

/// The acceptances that `heads` lists, as `log` tells them.
fn accepted_in_force(heads: &HeadTable, log: &FlowRecordPrefix) -> Vec<OnAPersonsWord> {
    let accepted = heads.channel.accepted.iter();
    accepted
        .map(|(device, accepted)| {
            let said = log
                .records
                .iter()
                .find_map(|(_, cid, record)| match record {
                    FlowRecord::Event(event) if cid.to_string() == accepted.event => {
                        Some(halt(cid, event))
                    }
                    _ => None,
                });
            let (at, why) = said.map_or((None, None), |said| (said.at, Some(said.why)));
            OnAPersonsWord {
                device: device.clone(),
                cid: accepted.event.clone(),
                at,
                why,
            }
        })
        .collect()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HaltsAnswer {
    /// `clear`, `halted` or `unknown`.
    answer: &'static str,
    halts: Vec<Standing>,
    unknown: Vec<Unknown>,
    not_heard: Vec<NotHeard>,
    not_admitted: Vec<String>,
    /// Where the answer rests on a person's word at this device and not on that device's own.
    accepted: Vec<OnAPersonsWord>,
}

/// `epr flow halts`. Writes nothing.
pub(in crate::flow) fn run_halts(args: &[String]) -> FlowResult<ExitCode> {
    let (global, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("usage: {HALTS_USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    if !rest.is_empty() {
        return Err(usage_error("halts takes no argument", HALTS_USAGE));
    }
    let fold = read_fold(&global.root)?;
    let heads = fold.heads.clone().unwrap_or_default();
    let log = read_log(&fold.root)?;
    let store = indexed(&log);
    let (last, now) = last_look(|| read_fold(&global.root), Utc::now)?;
    let (halts, mut view) = reading(&fold, &log, &store, now);
    if heads_moved(&fold, &last) {
        view.moved();
    }
    let halts: Vec<Standing> = halts
        .into_iter()
        .map(|halt| Standing {
            devices: if halt.device.is_none() {
                receptions(&store, &heads, &fold, &halt.cid)
            } else {
                Vec::new()
            },
            halt,
        })
        .collect();
    let (answer, code) = if !halts.is_empty() {
        ("halted", ExitCode::from(HALTED))
    } else if !view.unknown.is_empty() {
        ("unknown", ExitCode::from(UNKNOWN))
    } else {
        ("clear", ExitCode::SUCCESS)
    };
    let answer = HaltsAnswer {
        answer,
        halts,
        unknown: view.unknown,
        not_heard: view.not_heard,
        not_admitted: view.not_admitted,
        accepted: accepted_in_force(&heads, &log),
    };
    if global.json {
        println!("{}", serde_json::to_string_pretty(&answer)?);
        return Ok(code);
    }
    println!("peer landing: {}", answer.answer);
    for standing in &answer.halts {
        println!("{}", line(&standing.halt));
        for device in &standing.devices {
            println!("  {}  {}", device.device, device.state);
        }
    }
    for unknown in &answer.unknown {
        println!(
            "unknown: {}: {}",
            named(unknown.device.as_deref()),
            unknown.cause
        );
    }
    print_not_heard(&answer.not_heard);
    print_not_admitted(&answer.not_admitted);
    for accepted in &answer.accepted {
        println!(
            "a person at this device accepted the doubt about {} at {}: {} ({}). This rests on that \
             person's word and not on that device's",
            accepted.device,
            accepted.at.as_deref().unwrap_or("an unstated time"),
            accepted.why.as_deref().unwrap_or("its record is gone from the log"),
            accepted.cid
        );
    }
    Ok(code)
}

#[cfg(test)]
mod tests;
